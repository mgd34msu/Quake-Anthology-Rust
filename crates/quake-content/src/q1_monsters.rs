// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base monster runtime. Port of the runtime layer of
//! `src/content/q1/base/monsters.ts` against the generated frame table in
//! `q1_monster_frames` and species table in `q1_species`.
//! Pure kernels (`HellKnightMelee`, `fish_idle_plays`) stay here; the driver,
//! state machine and registration table are the live-runtime layer.

use crate::q1_base_grunt as grunt;
use crate::q1_monster_actions as ma;
use crate::q1_monster_frames::{monster_frame, MonsterOp};
use crate::q1_projectiles as proj;
use crate::q1_species::{species_by_classname, BOUNDS_HUMAN};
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

/// Right axis for a yaw (roll 0): [sy, -cy, 0], matching `angleVectorsRule`.
fn yaw_right(yaw_deg: f64) -> [f64; 3] {
    let rad = yaw_deg * std::f64::consts::PI / 180.0;
    [f(rad.sin()), f(-rad.cos()), 0.0]
}

fn forward_from_angles(pitch_deg: f64, yaw_deg: f64) -> [f64; 3] {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    let pitch = pitch_deg * std::f64::consts::PI / 180.0;
    let cp = pitch.cos();
    let sp = pitch.sin();
    [f(cp * yaw.cos()), f(cp * yaw.sin()), f(-sp)]
}

/// Missile spawn record: the `createMissile` payload for `launchSpike` /
/// grenade / rocket / lavaball / meat spawns, computed with the
/// `q1_projectiles` kernels so callers can hand it to the live world.
#[derive(Clone, Debug, PartialEq)]
pub struct MissileSpawn {
    pub classname: String,
    pub model: String,
    pub owner: u32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub lifetime: f64,
    pub angular: [f64; 3],
    pub projectile: String,
}

/// Backpack drop record (`dropBackpack` contents at the monster origin).
#[derive(Clone, Debug, PartialEq)]
pub struct BackpackSpawn {
    pub origin: [f64; 3],
    pub shells: i64,
    pub nails: i64,
    pub rockets: i64,
    pub cells: i64,
}

/// One-shot host effect (muzzleflash, lava-splash, tar-explosion, teleport).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectSpawn {
    pub kind: String,
    pub origin: [f64; 3],
    pub owner: Option<u32>,
}

/// Wizard fast-fire timer payload (`wizardFast`).
#[derive(Clone, Debug, PartialEq)]
pub struct WizardShot {
    pub origin: [f64; 3],
    pub enemy: u32,
    pub right: [f64; 3],
    pub delay: f64,
}

/// Lightning beam record (`castLightning` start/end at the monster).
#[derive(Clone, Debug, PartialEq)]
pub struct LightningBeam {
    pub owner: u32,
    pub start: [f64; 3],
    pub end: [f64; 3],
}

/// Meat spray record (`spawnMeatSpray`).
#[derive(Clone, Debug, PartialEq)]
pub struct MeatSpray {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
}

/// Shambler light actor payload (`sham_magic3`): the `shambler_light`
/// actor spawned at the shambler origin with the shambler angles.
#[derive(Clone, Debug, PartialEq)]
pub struct ShamblerLightSpawn {
    pub classname: String,
    pub model: String,
    pub owner: u32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub lifetime: f64,
}

/// Minimal seam for `Q1EntityServices` + host body/combat queries.
/// Implementations bind to the live world; tests use a mock.
pub trait MonsterHost {
    fn time(&self) -> f64;
    fn health(&self, actor: u32) -> f64;
    fn is_player(&self, actor: u32) -> bool;
    fn random(&mut self) -> f64;
    fn body_origin(&self, actor: u32) -> [f64; 3];
    fn velocity(&self, actor: u32) -> [f64; 3];
    fn players(&self) -> Vec<u32>;
    fn visible(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool;
    fn clear_shot(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool;
    fn can_damage(&self, target: u32, attacker: u32) -> bool;
    fn classname(&self, actor: u32) -> String;
    fn play_sound(&mut self, entity: u32, path: &str);
    fn schedule_frame(&mut self, entity: u32, delay: f64);
    fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32);
    fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool;
    fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64);
    fn radius_damage(&mut self, inflictor: u32, attacker: u32, amount: f64);
    fn set_health(&mut self, actor: u32, health: i32);
    fn set_velocity(&mut self, actor: u32, velocity: [f64; 3]);
    fn remove_entity(&mut self, actor: u32);
    fn emit_effect(&mut self, effect: &EffectSpawn);
    fn spawn_missile(&mut self, spawn: &MissileSpawn);
    fn spawn_backpack(&mut self, spawn: &BackpackSpawn);
    fn spawn_wizard_shot(&mut self, shot: &WizardShot);
    fn fire_lightning(&mut self, beam: &LightningBeam);
    fn is_live(&self, actor: u32) -> bool;
    /// `game.host.checkBottom` for a `monsterJumpTouch` landing. The live
    /// host resolves this from world contents; the default stays ungrounded
    /// until that seam is wired.
    fn check_bottom(&self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    /// `game.body(actor).ground !== null` for a `monsterJumpTouch` landing.
    fn is_grounded(&self, actor: u32) -> bool {
        let _ = actor;
        false
    }
    /// Entity angles for a `wizardFastFire` target-basis lookup
    /// (`game.makeVectors(target.angles)` in TS). Defaults to zero angles
    /// until the live host wires the body angles table.
    fn body_angles(&self, actor: u32) -> [f64; 3] {
        let _ = actor;
        [0.0, 0.0, 0.0]
    }
    /// `game.setBody` origin half of `jump` (`origin + 1`). Defaults to a
    /// no-op until the live host wires body writes through.
    fn set_origin(&mut self, actor: u32, origin: [f64; 3]) {
        let _ = (actor, origin);
    }
    /// Spawn a `shambler_light` actor (`sham_magic3`). Hosts that wire
    /// creation return the light actor id, which the driver stores in
    /// `light_owner` for the frame/remove steps. The default keeps the
    /// previous one-shot effect until a live host wires creation.
    fn spawn_shambler_light(&mut self, spawn: &ShamblerLightSpawn) -> Option<u32> {
        self.emit_effect(&EffectSpawn {
            kind: "shambler_light".to_string(),
            origin: spawn.origin,
            owner: Some(spawn.owner),
        });
        None
    }
    /// Set the tracked light's frame (`sham_magic4` -> 1, `sham_magic5` -> 2).
    /// The default is a no-op until a live host wires the frame write.
    fn set_shambler_light_frame(&mut self, light: u32, frame: i32) {
        let _ = (light, frame);
    }
    /// Record monster spawn contribution toward `total_monsters`.
    fn add_total_monsters(&mut self, count: i32) {
        let _ = count;
    }
    /// Trace one lightning lane (`[start, end]`) against damageable actors.
    /// Live hosts override with exact entity traces; the default intersects
    /// known player + `enemy_hint` AABBs when unobstructed (`visible`).
    fn trace_lightning_lane(
        &mut self,
        owner: u32,
        start: [f64; 3],
        end: [f64; 3],
        enemy_hint: Option<u32>,
    ) -> Option<u32> {
        let mut candidates = self.players();
        if let Some(enemy) = enemy_hint {
            if !candidates.contains(&enemy) {
                candidates.push(enemy);
            }
        }
        let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let mut best: Option<(f64, u32)> = None;
        for candidate in candidates {
            if candidate == owner || self.health(candidate) <= 0.0 {
                continue;
            }
            let origin = self.body_origin(candidate);
            let min = [
                origin[0] + BOUNDS_HUMAN[0][0],
                origin[1] + BOUNDS_HUMAN[0][1],
                origin[2] + BOUNDS_HUMAN[0][2],
            ];
            let max = [
                origin[0] + BOUNDS_HUMAN[1][0],
                origin[1] + BOUNDS_HUMAN[1][1],
                origin[2] + BOUNDS_HUMAN[1][2],
            ];
            if let Some(t) = ray_aabb_hit_fraction(start, delta, min, max) {
                let hit_pt = [
                    start[0] + delta[0] * t,
                    start[1] + delta[1] * t,
                    start[2] + delta[2] * t,
                ];
                if self.visible(start, hit_pt) && best.map(|(bt, _)| t < bt).unwrap_or(true) {
                    best = Some((t, candidate));
                }
            }
        }
        best.map(|(_, actor)| actor)
    }
    /// Multi-pellet hitscan (`FireBullets`: `army_fire` 4 pellets, 4 dmg, `[0.1, 0.1, 0.0]` spread).
    #[allow(clippy::too_many_arguments)]
    fn fire_bullets(
        &mut self,
        shooter: u32,
        origin: [f64; 3],
        yaw: f64,
        direction: [f64; 3],
        count: i32,
        spread: [f64; 3],
        damage_per_pellet: f64,
        enemy_hint: Option<u32>,
    ) {
        let forward = yaw_forward(yaw);
        let right = yaw_right(yaw);
        let up = [0.0, 0.0, 1.0];
        let source = [
            f(origin[0] + forward[0] * 10.0),
            f(origin[1] + forward[1] * 10.0),
            f(origin[2] + BOUNDS_HUMAN[0][2] - 1.0
                + (BOUNDS_HUMAN[1][2] - BOUNDS_HUMAN[0][2]) * 0.7),
        ];
        let mut candidates = self.players();
        if let Some(enemy) = enemy_hint {
            if !candidates.contains(&enemy) {
                candidates.push(enemy);
            }
        }
        let mut pending: Option<u32> = None;
        let mut total = 0.0;
        for _ in 0..count {
            let rx = self.random() * 2.0 - 1.0;
            let ry = self.random() * 2.0 - 1.0;
            let ray = [
                f(direction[0] + right[0] * rx * spread[0] + up[0] * ry * spread[1]),
                f(direction[1] + right[1] * rx * spread[0] + up[1] * ry * spread[1]),
                f(direction[2] + right[2] * rx * spread[0] + up[2] * ry * spread[1]),
            ];
            let delta = [ray[0] * 2048.0, ray[1] * 2048.0, ray[2] * 2048.0];
            let mut best: Option<(f64, u32)> = None;
            for &candidate in &candidates {
                if candidate == shooter || self.health(candidate) <= 0.0 {
                    continue;
                }
                let c_origin = self.body_origin(candidate);
                let min = [
                    c_origin[0] + BOUNDS_HUMAN[0][0],
                    c_origin[1] + BOUNDS_HUMAN[0][1],
                    c_origin[2] + BOUNDS_HUMAN[0][2],
                ];
                let max = [
                    c_origin[0] + BOUNDS_HUMAN[1][0],
                    c_origin[1] + BOUNDS_HUMAN[1][1],
                    c_origin[2] + BOUNDS_HUMAN[1][2],
                ];
                if let Some(t) = ray_aabb_hit_fraction(source, delta, min, max) {
                    let hit_pt = [
                        source[0] + delta[0] * t,
                        source[1] + delta[1] * t,
                        source[2] + delta[2] * t,
                    ];
                    if self.visible(source, hit_pt) && best.map(|(bt, _)| t < bt).unwrap_or(true) {
                        best = Some((t, candidate));
                    }
                }
            }
            if let Some((_, target)) = best {
                if self.can_damage(target, shooter) {
                    if pending != Some(target) {
                        if let Some(prev) = pending {
                            if self.is_live(prev) {
                                self.deal_damage(prev, shooter, total);
                            }
                        }
                        pending = Some(target);
                        total = 0.0;
                    }
                    total += damage_per_pellet;
                }
            }
        }
        if let Some(prev) = pending {
            if self.is_live(prev) {
                self.deal_damage(prev, shooter, total);
            }
        }
    }
}

fn ray_aabb_hit_fraction(
    start: [f64; 3],
    delta: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
) -> Option<f64> {
    let mut t_near = f64::NEG_INFINITY;
    let mut t_far = f64::INFINITY;
    for i in 0..3 {
        let d = delta[i];
        if d == 0.0 {
            if start[i] < min[i] || start[i] > max[i] {
                return None;
            }
            continue;
        }
        let mut a = (min[i] - start[i]) / d;
        let mut b = (max[i] - start[i]) / d;
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        if a > t_near {
            t_near = a;
        }
        if b < t_far {
            t_far = b;
        }
        if t_near > t_far {
            return None;
        }
    }
    if t_far < 0.0 || t_near > 1.0 {
        return None;
    }
    Some(t_near.max(0.0))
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
    pub velocity: [f64; 3],
    pub view_ofs_z: f64,
    pub ideal_yaw: f64,
    pub current_yaw: f64,
    pub yaw_speed: f64,
    pub attack_state: String,
    pub movement_flags: i32,
    pub damageable: bool,
    pub melee: HellKnightMelee,
    pub callback_prefix: String,
    /// Species row for non-base (mission-pack) drivers; `spec()`
    /// prefers it over the base table lookup.
    pub spec_override: Option<crate::q1_species::Species>,
    pub skill: i32,
    pub bloody_nightmare: bool,
    pub infected: bool,
    /// `monster.source?.jumpAttackGate` for `monsterJumpTouch` (MG1/MG3).
    pub jump_attack_gate: bool,
    /// `game.sourceItemStart !== null` for `monsterJumpTouch`.
    pub source_item_start: bool,
    /// `game.options.edition === "rerelease"` for the wizard target pitch.
    pub edition_rerelease: bool,
    /// MG3/DOPA suppress ammo backpack drops on Grunt/Enforcer/Ogre death.
    pub suppress_backpacks: bool,
    pub ammo_shells: f64,
    pub projectiles: i32,
    pub has_touch: bool,
    pub movement: String,
    pub finale_pending: bool,
    pub finish_finale_pending: bool,
    pub light_owner: Option<u32>,
    pub meat_sprays: Vec<MeatSpray>,
}

impl MonsterDriver {
    pub fn new(
        entity: u32,
        classname: &str,
        origin: [f64; 3],
        callback_prefix: &str,
    ) -> Result<Self, String> {
        let spec = species_by_classname(classname)
            .ok_or_else(|| format!("Unknown Q1 monster classname: {classname}"))?;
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
            velocity: [0.0, 0.0, 0.0],
            view_ofs_z: if spec.species == "fish" { 10.0 } else { 25.0 },
            ideal_yaw: 0.0,
            current_yaw: 0.0,
            yaw_speed: 20.0,
            attack_state: "straight".to_string(),
            movement_flags: 0,
            damageable: false,
            melee: HellKnightMelee::default(),
            callback_prefix: callback_prefix.to_string(),
            spec_override: None,
            skill: 1,
            bloody_nightmare: false,
            infected: false,
            jump_attack_gate: false,
            source_item_start: false,
            edition_rerelease: false,
            suppress_backpacks: callback_prefix.starts_with("mg3")
                || callback_prefix.starts_with("dopa"),
            ammo_shells: 0.0,
            projectiles: 0,
            has_touch: false,
            movement: "step".to_string(),
            finale_pending: false,
            finish_finale_pending: false,
            light_owner: None,
            meat_sprays: Vec::new(),
        })
    }

    pub fn spec(&self) -> crate::q1_species::Species {
        if let Some(spec) = &self.spec_override {
            return spec.clone();
        }
        // Re-fetch by classname so callers can read the generated table.
        // Falls back to a minimal spec if the name was mutated.
        species_by_classname(&self.classname)
            .cloned()
            .expect("driver species must be registered")
    }

    /// Driver for a mission-pack species: same lifecycle as
    /// [`MonsterDriver::new`], with the species row supplied by the
    /// pack composition instead of the base table.
    pub fn new_with_spec(
        entity: u32,
        classname: &str,
        origin: [f64; 3],
        callback_prefix: &str,
        spec: crate::q1_species::Species,
    ) -> Self {
        let stand = spec.stand.to_string();
        let health = spec.health as f64;
        let species = spec.species.to_string();
        let view_ofs_z = if spec.movement == "swim" { 10.0 } else { 25.0 };
        let movement = match spec.movement {
            "fly" => "fly",
            "swim" => "step",
            _ => "step",
        }
        .to_string();
        Self {
            entity,
            classname: classname.to_string(),
            species: species.clone(),
            state: MonsterState {
                species,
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
            health,
            origin,
            velocity: [0.0, 0.0, 0.0],
            view_ofs_z,
            ideal_yaw: 0.0,
            current_yaw: 0.0,
            yaw_speed: 20.0,
            attack_state: "straight".to_string(),
            movement_flags: 0,
            damageable: false,
            melee: HellKnightMelee::default(),
            callback_prefix: callback_prefix.to_string(),
            spec_override: Some(spec),
            skill: 1,
            bloody_nightmare: false,
            infected: false,
            jump_attack_gate: false,
            source_item_start: false,
            edition_rerelease: false,
            suppress_backpacks: callback_prefix.starts_with("mg3")
                || callback_prefix.starts_with("dopa"),
            ammo_shells: 0.0,
            projectiles: 0,
            has_touch: false,
            movement,
            finale_pending: false,
            finish_finale_pending: false,
            light_owner: None,
            meat_sprays: Vec::new(),
        }
    }

    pub fn eye(&self) -> [f64; 3] {
        [
            self.origin[0],
            self.origin[1],
            self.origin[2] + self.view_ofs_z,
        ]
    }

    pub fn eye_at(&self, origin: [f64; 3], ofs_z: f64) -> [f64; 3] {
        [origin[0], origin[1], origin[2] + ofs_z]
    }

    pub fn range_to(&self, target_origin: [f64; 3]) -> f64 {
        length(vsub(target_origin, self.origin))
    }

    pub fn set_route(&mut self, _goal: Option<u32>, pause_until: f64) {
        // The route goal itself is applied by `update_route` (see
        // `set_monster_route`); this entry only stamps the pause clock.
        self.state.pause_until = pause_until;
    }

    pub fn attack_finished_reset(
        &mut self,
        seconds: f64,
        time: f64,
        edition_rerelease: bool,
        skill: i32,
    ) {
        self.state.refired = false;
        if edition_rerelease || skill != 3 {
            self.state.attack_finished = f(time + seconds);
        }
    }

    pub fn attack_finished(
        &mut self,
        seconds: f64,
        time: f64,
        edition_rerelease: bool,
        skill: i32,
    ) {
        self.attack_finished_reset(seconds, time, edition_rerelease, skill);
    }

    /// `BaseMonster::play`: resolve frame, advance current/next, emit ops.
    /// Classic early-outs (`boss_idle1`/`f_death2`, `f_death21`,
    /// `sham_magic11` on nightmare) return before the op loop, matching
    /// `monsters.ts` `play`.
    pub fn play<H: MonsterHost>(
        &mut self,
        host: &mut H,
        name: &str,
        edition_classic: bool,
    ) -> Result<FrameStep, String> {
        if !host.is_live(self.entity) {
            return Err(format!("Missing Q1 source animation {name}"));
        }
        let frame =
            monster_frame(name).ok_or_else(|| format!("Missing Q1 source animation {name}"))?;
        let shift = if edition_classic {
            classic_frame_shift(name)
        } else {
            0
        };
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
        if edition_classic {
            if name == "boss_idle1" || name == "f_death2" {
                return Ok(step);
            }
            if name == "f_death21" {
                step.solid_none = true;
                return Ok(step);
            }
            if name == "sham_magic11" && self.skill == 3 {
                self.cast_lightning(host);
                return Ok(step);
            }
        }
        // Snapshot ops so nested play() calls from ai/action dispatch do not
        // alias the static table.
        let ops: Vec<MonsterOp> = frame.operations.to_vec();
        for op in ops {
            if !host.is_live(self.entity) {
                return Ok(step);
            }
            match op {
                MonsterOp::Ai { mode, distance } => {
                    step.ai_modes.push((mode.to_string(), distance));
                    self.ai_dispatch(host, mode, distance, None);
                }
                MonsterOp::Sound {
                    path,
                    channel: _,
                    attenuation: _,
                    comparison,
                    chance,
                } => {
                    if path == "fish/idle.wav" {
                        if let Some(next_wait) =
                            fish_idle_plays(host.time(), self.idle_until, host.random())
                        {
                            host.play_sound(self.entity, path);
                            step.sounds.push(path.to_string());
                            self.idle_until = next_wait;
                        }
                    } else if chance < 0.0 {
                        host.play_sound(self.entity, path);
                        step.sounds.push(path.to_string());
                    } else {
                        let r = host.random();
                        let plays = if comparison == "greater" {
                            r > chance
                        } else {
                            r < chance
                        };
                        if plays {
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
                    self.monster_action(host, action, edition_classic);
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
        self.attack_finished(1.0, host.time(), self.edition_rerelease, self.skill);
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
    pub fn melee<H: MonsterHost>(
        &mut self,
        host: &mut H,
        range: f64,
        scale: f64,
        rolls: usize,
    ) -> f64 {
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
    pub fn ai_dispatch<H: MonsterHost>(
        &mut self,
        host: &mut H,
        mode: &str,
        distance: i32,
        route: Option<u32>,
    ) {
        match mode {
            "stand" | "walk" | "run" => self.state.mode = mode.to_string(),
            _ => {}
        }
        match mode {
            "stand" => {
                if host.time() > self.state.pause_until
                    && route.is_some()
                    && self.spec().walk != self.spec().stand
                {
                    let walk = self.spec().walk.to_string();
                    let classic = !self.edition_rerelease;
                    self.play(host, &walk, classic).ok();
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
                    let classic = !self.edition_rerelease;
                    self.play(host, &stand, classic).ok();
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
                    let right = yaw_right(self.current_yaw);
                    let shifted = [
                        target[0] - right[0] * 30.0,
                        target[1] - right[1] * 30.0,
                        target[2],
                    ];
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
        let target_valid = enemy
            .map(|e| {
                let h = host.health(e);
                h > 0.0
            })
            .unwrap_or(false);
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
            let fallback = if self.state.path.is_empty() {
                self.spec().stand.to_string()
            } else {
                self.spec().walk.to_string()
            };
            let classic = !self.edition_rerelease;
            self.play(host, &fallback, classic).ok();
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
                    let classic = !self.edition_rerelease;
                    self.play(host, &m, classic).ok();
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
            let classic = !self.edition_rerelease;
            self.play(host, &run, classic).ok();
            self.attack_finished(1.0, host.time(), self.edition_rerelease, self.skill);
        }
    }

    pub fn update_route<H: MonsterHost>(&mut self, host: &mut H, route: Option<u32>) {
        let classic = !self.edition_rerelease;
        if route.is_none() || self.state.pause_until > host.time() {
            self.state.mode = "stand".to_string();
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, classic).ok();
            return;
        }
        if self.state.mode == "stand" {
            self.state.mode = "walk".to_string();
            let walk = self.spec().walk.to_string();
            self.play(host, &walk, classic).ok();
        }
    }

    /// Wizard slide mode (`wizardMove`): switch between strafing and running.
    pub fn wizard_move<H: MonsterHost>(&mut self, host: &mut H, sliding: bool) {
        if self.sliding == sliding {
            return;
        }
        self.sliding = sliding;
        let frame = if sliding { "wiz_side1" } else { "wiz_run1" };
        let classic = !self.edition_rerelease;
        self.play(host, frame, classic).ok();
    }

    /// `BaseMonster::tryAttack`: distance/chance gate, sets attack_state.
    pub fn try_attack<H: MonsterHost>(&mut self, host: &mut H) -> bool {
        let (target_origin, enemy, spec_name) = match self.state.enemy {
            Some(e) => (host.body_origin(e), e, self.species.clone()),
            None => return false,
        };
        let distance = self.range_to(target_origin);
        if spec_name == "army" {
            return self.army_check_attack(host, distance);
        }
        if spec_name == "dog" {
            return self.dog_check_attack(host, distance, target_origin);
        }
        if spec_name == "demon" {
            if distance < 120.0 {
                self.attack_state = "melee".to_string();
                return true;
            }
            let spec = self.spec();
            let vertical = grunt::dog_check_vertical(
                self.origin[2],
                spec.bounds[0][2],
                spec.bounds[1][2],
                target_origin[2],
                BOUNDS_HUMAN[0][2],
                BOUNDS_HUMAN[1][2],
            );
            let delta = vsub(target_origin, self.origin);
            let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
            if !vertical || horizontal < 100.0 || (horizontal > 200.0 && host.random() < 0.9) {
                return false;
            }
            host.play_sound(self.entity, "demon/djump.wav");
            self.attack_state = "missile".to_string();
            return true;
        }
        let spec = self.spec();
        let from_eye = self.eye();
        let to_eye = self.eye_at(target_origin, 25.0);
        let clear = host.clear_shot(from_eye, to_eye);
        let specialized = self.classname == "monster_ogre" || spec_name == "shambler";
        let is_wizard = spec_name == "wizard";
        if !specialized && !is_wizard && !clear {
            return false;
        }
        if distance < 120.0 && spec.melee && (!specialized || host.can_damage(enemy, self.entity)) {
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
            if is_wizard {
                self.wizard_move(host, false);
            }
            return false;
        }
        if (specialized || is_wizard) && !clear {
            if is_wizard {
                self.wizard_move(host, false);
            }
            return false;
        }
        if specialized {
            let back = if spec_name == "shambler" { 2.0 } else { 1.0 };
            self.attack_finished(
                back + 2.0 * host.random(),
                host.time(),
                self.edition_rerelease,
                self.skill,
            );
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
            if is_wizard {
                let slide = distance < 500.0;
                self.wizard_move(host, slide);
            }
            return false;
        }
        if is_wizard {
            self.sliding = false;
            self.attack_state = "missile".to_string();
            return true;
        }
        let classic = !self.edition_rerelease;
        if spec_name == "zombie" {
            let r = host.random();
            let name = if r < 0.3 {
                "zombie_atta1"
            } else if r < 0.6 {
                "zombie_attb1"
            } else {
                "zombie_attc1"
            };
            self.play(host, name, classic).ok();
        } else if let Some(missile) = spec.missile {
            let m = missile.to_string();
            self.play(host, &m, classic).ok();
        }
        self.attack_finished(
            2.0 * host.random(),
            host.time(),
            self.edition_rerelease,
            self.skill,
        );
        let _ = enemy;
        true
    }

    /// `armyCheckAttack` (`grunt.ts`): clear trace + grunt chance ladder.
    pub fn army_check_attack<H: MonsterHost>(&mut self, host: &mut H, distance: f64) -> bool {
        let from_eye = self.eye();
        let enemy_origin = self
            .state
            .enemy
            .map(|e| host.body_origin(e))
            .unwrap_or([0.0, 0.0, 0.0]);
        let to_eye = self.eye_at(enemy_origin, 25.0);
        if !host.clear_shot(from_eye, to_eye) {
            return false;
        }
        if !grunt::army_check_attack(
            distance,
            host.time(),
            self.state.attack_finished,
            host.random(),
        ) {
            return false;
        }
        let classic = !self.edition_rerelease;
        self.play(host, "army_atk1", classic).ok();
        let cooldown = grunt::attack_finished(host.random());
        self.attack_finished(cooldown, host.time(), self.edition_rerelease, self.skill);
        if grunt::army_lefty_flip(host.random()) {
            self.lefty = !self.lefty;
        }
        true
    }

    /// `dogCheckAttack` (`grunt.ts`): bite inside 120, leap 80..150 when
    /// vertical ranges overlap.
    pub fn dog_check_attack<H: MonsterHost>(
        &mut self,
        _host: &mut H,
        distance: f64,
        target_origin: [f64; 3],
    ) -> bool {
        let spec = self.spec();
        let vertical = grunt::dog_check_vertical(
            self.origin[2],
            spec.bounds[0][2],
            spec.bounds[1][2],
            target_origin[2],
            BOUNDS_HUMAN[0][2],
            BOUNDS_HUMAN[1][2],
        );
        let delta = vsub(target_origin, self.origin);
        let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        match grunt::dog_check_attack(distance, vertical, horizontal) {
            Some("melee") => {
                self.attack_state = "melee".to_string();
                true
            }
            Some("missile") => {
                self.attack_state = "missile".to_string();
                true
            }
            _ => false,
        }
    }

    /// `BaseMonster::pain`: species frame selection + cooldown.
    /// Nightmare extends the cooldown after every call, including early-outs.
    pub fn pain<H: MonsterHost>(
        &mut self,
        host: &mut H,
        attacker: Option<u32>,
        damage: f64,
        skill: i32,
    ) -> Option<String> {
        if (self.movement_flags & 32) != 0 {
            self.retaliate(host, attacker);
        }
        let time = host.time();
        let frame = self.pain_frame(host, damage, time);
        if skill == 3 {
            self.state.pain_finished = f(time + 5.0);
        }
        let name = frame?;
        let classic = !self.edition_rerelease;
        self.play(host, &name, classic).ok();
        Some(name)
    }

    fn pain_frame<H: MonsterHost>(
        &mut self,
        host: &mut H,
        damage: f64,
        time: f64,
    ) -> Option<String> {
        match self.species.as_str() {
            "zombie" => {
                host.set_health(self.entity, 60);
                if damage < 9.0 || self.in_pain == 2 {
                    return None;
                }
                if damage >= 25.0 {
                    self.in_pain = 2;
                    Some("zombie_paine1".to_string())
                } else if self.in_pain != 0 {
                    self.state.pain_finished = f(time + 3.0);
                    None
                } else if self.state.pain_finished > time {
                    self.in_pain = 2;
                    Some("zombie_paine1".to_string())
                } else {
                    self.in_pain = 1;
                    let r = host.random();
                    let name = if r < 0.25 {
                        "zombie_paina1"
                    } else if r < 0.5 {
                        "zombie_painb1"
                    } else if r < 0.75 {
                        "zombie_painc1"
                    } else {
                        "zombie_paind1"
                    };
                    Some(name.to_string())
                }
            }
            "fish" => Some("f_pain1".to_string()),
            "wizard" => {
                host.play_sound(self.entity, "wizard/wpain.wav");
                if host.random() * 70.0 > damage {
                    None
                } else {
                    Some("wiz_pain1".to_string())
                }
            }
            "shambler" => {
                host.play_sound(self.entity, "shambler/shurt2.wav");
                if host.health(self.entity) <= 0.0
                    || host.random() * 400.0 > damage
                    || self.state.pain_finished > time
                {
                    None
                } else {
                    self.state.pain_finished = f(time + 2.0);
                    Some("sham_pain1".to_string())
                }
            }
            "demon" => {
                if self.has_touch || self.state.pain_finished > time {
                    None
                } else {
                    self.state.pain_finished = f(time + 1.0);
                    host.play_sound(self.entity, "demon/dpain1.wav");
                    if host.random() * 200.0 > damage {
                        None
                    } else {
                        Some("demon1_pain1".to_string())
                    }
                }
            }
            "knight" => {
                if self.state.pain_finished > time {
                    None
                } else {
                    let r = host.random();
                    host.play_sound(self.entity, "knight/khurt.wav");
                    self.state.pain_finished = f(time + 1.0);
                    Some(if r < 0.85 {
                        "knight_pain1".to_string()
                    } else {
                        "knight_painb1".to_string()
                    })
                }
            }
            "enforcer" => {
                let r = host.random();
                if self.state.pain_finished > time {
                    None
                } else {
                    host.play_sound(
                        self.entity,
                        if r < 0.5 {
                            "enforcer/pain1.wav"
                        } else {
                            "enforcer/pain2.wav"
                        },
                    );
                    self.state.pain_finished = f(time + if r < 0.7 { 1.0 } else { 2.0 });
                    let name = if r < 0.2 {
                        "enf_paina1"
                    } else if r < 0.4 {
                        "enf_painb1"
                    } else if r < 0.7 {
                        "enf_painc1"
                    } else {
                        "enf_paind1"
                    };
                    Some(name.to_string())
                }
            }
            "ogre" => {
                if self.state.pain_finished > time {
                    None
                } else {
                    host.play_sound(self.entity, "ogre/ogpain1.wav");
                    let r = host.random();
                    self.state.pain_finished = f(time + if r < 0.75 { 1.0 } else { 2.0 });
                    let name = if r < 0.25 {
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
                    Some(name.to_string())
                }
            }
            "hellknight" => {
                if self.state.pain_finished > time {
                    None
                } else {
                    host.play_sound(self.entity, "hknight/pain1.wav");
                    if time - self.state.pain_finished <= 5.0 && host.random() * 30.0 > damage {
                        None
                    } else {
                        self.state.pain_finished = f(time + 1.0);
                        Some("hknight_pain1".to_string())
                    }
                }
            }
            "shalrath" => {
                if self.state.pain_finished > time {
                    None
                } else {
                    host.play_sound(self.entity, "shalrath/pain.wav");
                    self.state.pain_finished = f(time + 3.0);
                    Some("shal_pain1".to_string())
                }
            }
            "army" => {
                if self.state.pain_finished > time {
                    None
                } else {
                    let r = host.random();
                    self.state.pain_finished = f(time + grunt::army_pain_duration(r));
                    let sound = grunt::army_pain_sound(r);
                    host.play_sound(self.entity, sound);
                    Some(grunt::army_pain_frame(r).to_string())
                }
            }
            "dog" => {
                host.play_sound(self.entity, "dog/dpain1.wav");
                Some(grunt::dog_pain_frame(host.random()).to_string())
            }
            _ => None,
        }
    }

    /// `BaseMonster::die`: gib gate then species death frame.
    /// `oldone` delegates to the provider finale via `finale_pending`;
    /// `army`/`dog` death frames mirror `monsters.ts` `die`.
    pub fn die<H: MonsterHost>(
        &mut self,
        host: &mut H,
        attacker: Option<u32>,
        on_gib: &mut impl FnMut(&str),
    ) -> Option<String> {
        if self.counted_death {
            return None;
        }
        if self.species == "oldone" {
            self.state.enemy = attacker;
            self.damageable = false;
            self.finale_pending = true;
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
            "wizard" => {
                self.movement = "toss".to_string();
                self.movement_flags &= !1;
                "wiz_death1"
            }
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
            "army" => {
                host.play_sound(self.entity, "soldier/death1.wav");
                if host.random() < 0.5 {
                    "army_die1"
                } else {
                    "army_cdie1"
                }
            }
            "dog" => {
                host.play_sound(self.entity, "dog/ddeath.wav");
                if host.random() > 0.5 {
                    "dog_die1"
                } else {
                    "dog_dieb1"
                }
            }
            _ => return None,
        };
        let name = frame.to_string();
        let classic = !self.edition_rerelease;
        self.play(host, &name, classic).ok();
        Some(name)
    }

    pub fn count_kill<H: MonsterHost>(&mut self, host: &mut H) {
        if self.counted_death {
            return;
        }
        self.counted_death = true;
        let _ = host;
    }

    /// `total_monsters` contribution (`progs106/monsters.qc:195, 232` vs Rerelease):
    /// crucified zombies contribute 0; Classic Rotfish (`monster_fish`) increments
    /// `total_monsters` twice (`2`), vs once (`1`) in Rerelease.
    pub fn total_monsters_count(&self) -> i32 {
        if self.species == "zombie" && (self.movement_flags & 1) != 0 {
            0
        } else if (self.species == "fish" || self.classname == "monster_fish")
            && !self.edition_rerelease
        {
            2
        } else {
            1
        }
    }

    pub fn gib_death<H: MonsterHost>(
        &mut self,
        host: &mut H,
        on_gib: &mut impl FnMut(&str),
    ) -> bool {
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
        let count_delta = self.total_monsters_count();
        if count_delta > 0 {
            host.add_total_monsters(count_delta);
        }
        self.health = spec.health as f64;
        host.set_health(self.entity, spec.health);
        self.yaw_speed = if spec.movement == "fly" || spec.movement == "swim" {
            10.0
        } else {
            20.0
        };
        if !crucified && spec.movement != "boss" {
            if spec.movement == "fly" {
                self.movement_flags |= 1;
            } else if spec.movement == "swim" {
                self.movement_flags |= 2;
            }
        }
        if self.species == "boss" {
            self.damageable = false;
            return SpawnOutcome {
                crucified,
                boss: true,
                oldone: false,
                start_pending: false,
            };
        }
        if self.species == "oldone" {
            self.damageable = true;
            self.next_frame = "old_idle1".to_string();
            host.schedule_frame(self.entity, 0.1);
            return SpawnOutcome {
                crucified,
                boss: false,
                oldone: true,
                start_pending: false,
            };
        }
        if crucified {
            self.current_frame = "zombie_cruc1".to_string();
            self.next_frame = "zombie_cruc1".to_string();
            return SpawnOutcome {
                crucified,
                boss: false,
                oldone: false,
                start_pending: false,
            };
        }
        let delay = 0.1 + host.random() * 0.5;
        host.schedule_frame(self.entity, delay);
        SpawnOutcome {
            crucified,
            boss: false,
            oldone: false,
            start_pending: true,
        }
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
        let classic = !self.edition_rerelease;
        if self.state.path.is_empty() {
            self.state.pause_until = f(99999999.0);
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, classic).ok();
        } else if self.spec().movement == "swim" || path_corner {
            let walk = self.spec().walk.to_string();
            self.play(host, &walk, classic).ok();
        } else {
            self.state.pause_until = f(99999999.0);
            let stand = self.spec().stand.to_string();
            self.play(host, &stand, classic).ok();
        }
    }

    pub fn think_frame<H: MonsterHost>(
        &mut self,
        host: &mut H,
        edition_classic: bool,
    ) -> Result<FrameStep, String> {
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

    fn has_line_of_sight<H: MonsterHost>(&self, host: &H) -> bool {
        match self.state.enemy {
            Some(e) => host.visible(self.eye(), self.eye_at(host.body_origin(e), 25.0)),
            None => false,
        }
    }

    fn forward(&self) -> [f64; 3] {
        yaw_forward(self.current_yaw)
    }

    fn right(&self) -> [f64; 3] {
        yaw_right(self.current_yaw)
    }

    fn up(&self) -> [f64; 3] {
        [0.0, 0.0, 1.0]
    }

    fn distance(&self, target: [f64; 3]) -> f64 {
        self.range_to(target)
    }

    /// `meat` (`monster-actions.ts`): spawn a meat spray from the monster.
    pub fn meat<H: MonsterHost>(&mut self, host: &mut H, side: i32) {
        let right = self.right();
        let velocity = ma::meat_velocity(right, side, host.random());
        let forward = self.forward();
        let origin = [
            self.origin[0] + forward[0] * 16.0,
            self.origin[1] + forward[1] * 16.0,
            self.origin[2] + forward[2] * 16.0,
        ];
        let spray = MeatSpray {
            origin,
            velocity: [
                velocity[0],
                velocity[1],
                proj::meat_z(velocity[2], host.random()),
            ],
        };
        self.meat_sprays.push(spray.clone());
        let spawn = MissileSpawn {
            classname: "meat_spray".to_string(),
            model: "progs/zom_gib.mdl".to_string(),
            owner: self.entity,
            origin: spray.origin,
            velocity: spray.velocity,
            lifetime: proj::MEAT_SPRAY_LIFETIME,
            angular: proj::MEAT_SPRAY_ANGULAR,
            projectile: "none".to_string(),
        };
        host.spawn_missile(&spawn);
    }

    /// `chainsaw` (`monster-actions.ts`): charge, melee, optional meat.
    pub fn chainsaw<H: MonsterHost>(&mut self, host: &mut H, side: i32) {
        if self.state.enemy.is_none() {
            return;
        }
        self.ai_dispatch(host, "charge", ma::CHAINSAW_CHARGE, None);
        let enemy = self.state.enemy.unwrap();
        let target = host.body_origin(enemy);
        if !ma::chainsaw_melee(self.distance(target), host.can_damage(enemy, self.entity)) {
            return;
        }
        self.melee(host, 100.0, 4.0, 3);
        if side != 0 {
            self.meat(host, side);
        }
    }

    /// `jump` (`monster-actions.ts`): launch forward 600 with a z lift.
    pub fn jump<H: MonsterHost>(&mut self, host: &mut H, tar: bool) {
        if tar {
            self.movement = "bounce".to_string();
        }
        self.counter = 0;
        self.movement_flags &= !512;
        let forward = self.forward();
        let z_lift = if tar {
            ma::tar_jump_z(host.random())
        } else {
            ma::JUMP_Z
        };
        let velocity = ma::jump_velocity(forward, z_lift);
        self.velocity = velocity;
        self.origin = ma::jump_origin(self.origin);
        host.set_origin(self.entity, self.origin);
        self.has_touch = true;
        host.set_velocity(self.entity, velocity);
    }

    /// `dropBackpack` at the monster origin (enforcer/ogre/grunt drops).
    pub fn drop_backpack<H: MonsterHost>(
        &mut self,
        host: &mut H,
        shells: i64,
        nails: i64,
        rockets: i64,
        cells: i64,
    ) {
        let origin = proj::backpack_origin(self.origin);
        let spawn = BackpackSpawn {
            origin,
            shells,
            nails,
            rockets,
            cells,
        };
        host.spawn_backpack(&spawn);
    }

    /// `castLightning` (`projectiles.ts`): beam + up to three hits.
    pub fn cast_lightning<H: MonsterHost>(&mut self, host: &mut H) {
        let target = match self.state.enemy {
            Some(e) => host.body_origin(e),
            None => return,
        };
        self.face(host);
        let start = proj::lightning_origin(self.origin);
        let aim = proj::lightning_target(target);
        let direction = normalize(vsub(aim, start));
        let end = [
            self.origin[0] + direction[0] * proj::LIGHTNING_RANGE,
            self.origin[1] + direction[1] * proj::LIGHTNING_RANGE,
            self.origin[2] + direction[2] * proj::LIGHTNING_RANGE,
        ];
        let beam = LightningBeam {
            owner: self.entity,
            start,
            end,
        };
        host.fire_lightning(&beam);
        let delta = normalize(vsub(end, start));
        let side = proj::lightning_side(delta);
        let mut hit: Vec<u32> = Vec::new();
        for offset in [[0.0, 0.0, 0.0], side, [-side[0], -side[1], -side[2]]] {
            let lane_start = [
                f(start[0] + offset[0]),
                f(start[1] + offset[1]),
                f(start[2] + offset[2]),
            ];
            let lane_end = [
                f(end[0] + offset[0]),
                f(end[1] + offset[1]),
                f(end[2] + offset[2]),
            ];
            if let Some(victim) =
                host.trace_lightning_lane(self.entity, lane_start, lane_end, self.state.enemy)
            {
                if !hit.contains(&victim) {
                    hit.push(victim);
                    if host.can_damage(victim, self.entity) {
                        host.deal_damage(victim, self.entity, proj::LIGHTNING_DAMAGE as f64);
                    }
                }
            }
        }
    }

    /// `launchSpike` (`projectiles.ts`) via a `q1_projectiles` spawn record.
    pub fn launch_spike<H: MonsterHost>(
        &mut self,
        host: &mut H,
        origin: [f64; 3],
        velocity: [f64; 3],
        kind: &str,
    ) {
        let classname = match kind {
            "wizard" | "wizard2" => "wizard_spike".to_string(),
            "knight" => "knight_spike".to_string(),
            "superspike" => {
                if self.edition_rerelease {
                    "super_spike".to_string()
                } else {
                    "superspike".to_string()
                }
            }
            _ => "spike".to_string(),
        };
        let model = match kind {
            "wizard2" => "progs/w_spike2.mdl".to_string(),
            "wizard" => "progs/w_spike.mdl".to_string(),
            "knight" => "progs/k_spike.mdl".to_string(),
            _ => "progs/spike.mdl".to_string(),
        };
        let projectile = if kind == "superspike" {
            "superspike".to_string()
        } else {
            "spike".to_string()
        };
        host.spawn_missile(&MissileSpawn {
            classname,
            model,
            owner: self.entity,
            origin,
            velocity,
            lifetime: 6.0,
            angular: [0.0, 0.0, 0.0],
            projectile,
        });
    }

    /// `launchLaser` (`projectiles.ts`): enforcer bolt at 600.
    pub fn launch_laser<H: MonsterHost>(
        &mut self,
        host: &mut H,
        muzzle: [f64; 3],
        direction: [f64; 3],
        alt: bool,
    ) {
        let normalized = normalize(direction);
        let velocity = [
            normalized[0] * 600.0,
            normalized[1] * 600.0,
            normalized[2] * 600.0,
        ];
        host.spawn_missile(&MissileSpawn {
            classname: "enforcer_laser".to_string(),
            model: "progs/laser.mdl".to_string(),
            owner: self.entity,
            origin: muzzle,
            velocity,
            lifetime: 5.0,
            angular: [0.0, 0.0, 0.0],
            projectile: "none".to_string(),
        });
        let _ = alt;
    }

    /// `launchOgreGrenade` (`projectiles.ts`).
    pub fn launch_ogre_grenade<H: MonsterHost>(&mut self, host: &mut H) {
        let target = match self.state.enemy {
            Some(e) => host.body_origin(e),
            None => return,
        };
        host.emit_effect(&EffectSpawn {
            kind: "muzzleflash".to_string(),
            origin: self.origin,
            owner: Some(self.entity),
        });
        host.play_sound(self.entity, "weapons/grenade.wav");
        let direction = normalize(vsub(target, self.origin));
        let enemy_origin = target;
        let boost = enemy_origin[2] - self.origin[2];
        let dx = enemy_origin[0] - self.origin[0];
        let dy = enemy_origin[1] - self.origin[1];
        let distance = (dx * dx + dy * dy).sqrt();
        let right = self.right();
        let rand_z = host.random();
        let rand_right = host.random();
        let velocity = proj::ogre_grenade_velocity(
            direction,
            self.bloody_nightmare,
            self.projectiles,
            boost,
            distance,
            rand_z,
            right,
            rand_right,
        );
        host.spawn_missile(&MissileSpawn {
            classname: "ogre_grenade".to_string(),
            model: "progs/grenade.mdl".to_string(),
            owner: self.entity,
            origin: self.origin,
            velocity,
            lifetime: proj::OGRE_GRENADE_LIFE,
            angular: [
                proj::OGRE_GRENADE_ANGULAR,
                proj::OGRE_GRENADE_ANGULAR,
                proj::OGRE_GRENADE_ANGULAR,
            ],
            projectile: "none".to_string(),
        });
    }

    /// `launchZombieGrenade` (`projectiles.ts`) with a frame offset.
    pub fn launch_zombie_grenade<H: MonsterHost>(&mut self, host: &mut H, offset: [f64; 3]) {
        let target = match self.state.enemy {
            Some(e) => host.body_origin(e),
            None => return,
        };
        host.play_sound(self.entity, "zombie/z_shot1.wav");
        let forward = self.forward();
        let right = self.right();
        let up = self.up();
        let origin = proj::zombie_grenade_origin(self.origin, forward, right, up, offset);
        let direction = normalize(vsub(target, origin));
        let velocity = proj::zombie_grenade_velocity(direction);
        host.spawn_missile(&MissileSpawn {
            classname: "zombie_grenade".to_string(),
            model: "progs/zom_gib.mdl".to_string(),
            owner: self.entity,
            origin,
            velocity,
            lifetime: proj::ZOMBIE_GRENADE_LIFE,
            angular: proj::ZOMBIE_GRENADE_ANGULAR,
            projectile: "none".to_string(),
        });
    }

    /// `launchVoreBall` (`projectiles.ts`).
    pub fn launch_vore_ball<H: MonsterHost>(&mut self, host: &mut H) {
        let (target, enemy) = match self.state.enemy {
            Some(e) => (host.body_origin(e), e),
            None => return,
        };
        let origin = proj::vor_ball_origin(self.origin);
        let direction = proj::vor_ball_direction(target, self.origin);
        let velocity = [
            direction[0] * proj::VORE_BALL_SPEED,
            direction[1] * proj::VORE_BALL_SPEED,
            direction[2] * proj::VORE_BALL_SPEED,
        ];
        host.emit_effect(&EffectSpawn {
            kind: "muzzleflash".to_string(),
            origin: self.origin,
            owner: Some(self.entity),
        });
        host.play_sound(self.entity, "shalrath/attack2.wav");
        let _ = enemy;
        host.spawn_missile(&MissileSpawn {
            classname: "vore_ball".to_string(),
            model: "progs/v_spike.mdl".to_string(),
            owner: self.entity,
            origin,
            velocity,
            lifetime: 5.0,
            angular: [
                proj::VORE_BALL_ANGULAR,
                proj::VORE_BALL_ANGULAR,
                proj::VORE_BALL_ANGULAR,
            ],
            projectile: "none".to_string(),
        });
    }

    /// `wizardFast` (`monster-actions.ts`): schedule the two staggered shots.
    pub fn wizard_fast<H: MonsterHost>(&mut self, host: &mut H) {
        let enemy = match self.state.enemy {
            Some(e) => e,
            None => return,
        };
        host.play_sound(self.entity, "wizard/wattack.wav");
        let forward = self.forward();
        let right = self.right();
        for (side, delay) in ma::WIZARD_SHOTS {
            let origin = ma::wizard_fast_origin(self.origin, forward, right, side);
            let scaled = [
                right[0] * side as f64,
                right[1] * side as f64,
                right[2] * side as f64,
            ];
            host.spawn_wizard_shot(&WizardShot {
                origin,
                enemy,
                right: scaled,
                delay,
            });
        }
    }

    /// `wizardFastFire` (`monster-actions.ts`): fire one scheduled spike.
    pub fn wizard_fast_fire<H: MonsterHost>(&mut self, host: &mut H, shot: &WizardShot) {
        let target = host.body_origin(shot.enemy);
        if host.health(self.entity) <= 0.0 {
            return;
        }
        host.emit_effect(&EffectSpawn {
            kind: "muzzleflash".to_string(),
            origin: self.origin,
            owner: Some(self.entity),
        });
        let target_angles = host.body_angles(shot.enemy);
        let effective_angles = if self.edition_rerelease {
            [-target_angles[0], target_angles[1], target_angles[2]]
        } else {
            target_angles
        };
        let basis = crate::q1_types::vectors(effective_angles);
        let direction = ma::wizard_fast_direction(target, shot.right, shot.origin);
        host.play_sound(self.entity, "wizard/wattack.wav");
        self.launch_spike(
            host,
            shot.origin,
            [
                direction[0] * 600.0,
                direction[1] * 600.0,
                direction[2] * 600.0,
            ],
            "wizard",
        );
        if self.bloody_nightmare {
            let count = ma::wizard_fast_extra_count(host.random());
            for remaining in (1..=count).rev() {
                let side = ma::wizard_fast_spread_side(host.random(), host.random());
                let lift = ma::wizard_fast_lift(host.random(), host.random());
                let spread = ma::wizard_fast_spread(direction, basis.right, basis.up, side, lift);
                let speed = ma::wizard_fast_spread_speed(remaining, host.random());
                self.launch_spike(
                    host,
                    shot.origin,
                    [spread[0] * speed, spread[1] * speed, spread[2] * speed],
                    "wizard2",
                );
            }
        }
    }

    /// `hellKnightShot` (`monster-actions.ts`) for one magic frame.
    pub fn hellknight_shot<H: MonsterHost>(
        &mut self,
        host: &mut H,
        offset: i32,
        edition_classic: bool,
    ) {
        let target = match self.state.enemy {
            Some(e) => host.body_origin(e),
            None => return,
        };
        let delta = vsub(target, self.origin);
        let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        let pitch = ma::hellknight_pitch(delta[2], horizontal);
        let yaw = ma::hellknight_yaw(yaw_for(delta), offset);
        let effective_pitch = if edition_classic { pitch } else { -pitch };
        let forward = forward_from_angles(effective_pitch, yaw);
        let spec = self.spec();
        let centre = [
            (spec.bounds[0][0] + spec.bounds[1][0]) / 2.0,
            (spec.bounds[0][1] + spec.bounds[1][1]) / 2.0,
            (spec.bounds[0][2] + spec.bounds[1][2]) / 2.0,
        ];
        let muzzle = ma::hellknight_muzzle(centre, spec.bounds[0][2], self.infected);
        let origin = ma::hellknight_origin(self.origin, muzzle, forward);
        let direction = normalize(forward);
        let speed = ma::hellknight_speed(self.bloody_nightmare);
        let z_jitter = ma::hellknight_z_jitter(direction[2], host.random());
        let velocity = [direction[0] * speed, direction[1] * speed, z_jitter * speed];
        self.launch_spike(host, origin, velocity, "knight");
        host.play_sound(self.entity, "hknight/attack1.wav");
    }

    /// `bossFace` (`monster-actions.ts`): re-pick an alive player, then face.
    pub fn boss_face<H: MonsterHost>(&mut self, host: &mut H) {
        let missing = self.state.enemy.is_none();
        let enemy_health = self.state.enemy.map(|e| host.health(e)).unwrap_or(0.0);
        if ma::boss_retarget_due(missing, enemy_health, host.random()) {
            let players = host.players();
            let alive: Vec<bool> = players.iter().map(|p| host.health(*p) > 0.0).collect();
            let current = self
                .state
                .enemy
                .and_then(|cur| players.iter().position(|p| *p == cur));
            if let Some(index) = ma::boss_scan(current, &alive) {
                self.state.enemy = Some(players[index]);
            }
        }
        self.face(host);
    }

    /// `bossMissile` (`monster-actions.ts`): lob a lavaball.
    pub fn boss_missile<H: MonsterHost>(&mut self, host: &mut H, offset: [f64; 3]) {
        let enemy = match self.state.enemy {
            Some(e) => e,
            None => return,
        };
        let target = host.body_origin(enemy);
        let delta = vsub(target, self.origin);
        let horizontal = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        let pitch = ma::hellknight_pitch(delta[2], horizontal);
        let yaw = yaw_for(delta);
        let forward = forward_from_angles(pitch, yaw);
        let right = yaw_right(yaw);
        let origin = ma::boss_missile_origin(self.origin, forward, right, offset);
        let distance = length(vsub(target, origin));
        let enemy_velocity = host.velocity(enemy);
        let destination =
            ma::boss_missile_destination(target, enemy_velocity, distance, self.skill as i64);
        let direction = normalize(vsub(destination, origin));
        let velocity = [
            direction[0] * 300.0,
            direction[1] * 300.0,
            direction[2] * 300.0,
        ];
        host.spawn_missile(&MissileSpawn {
            classname: "chthon_lavaball".to_string(),
            model: "progs/lavaball.mdl".to_string(),
            owner: self.entity,
            origin,
            velocity,
            lifetime: ma::BOSS_MISSILE_LIFETIME,
            angular: ma::BOSS_MISSILE_ANGULAR,
            projectile: "rocket".to_string(),
        });
        host.play_sound(self.entity, "boss1/throw.wav");
        if host.health(enemy) <= 0.0 {
            let classic = !self.edition_rerelease;
            self.play(host, "boss_idle1", classic).ok();
        }
    }

    /// `armyFire` (`grunt.ts`): 4-pellet burst at the led enemy origin.
    pub fn army_fire<H: MonsterHost>(&mut self, host: &mut H) {
        self.face(host);
        host.play_sound(self.entity, "soldier/sattck1.wav");
        let enemy = match self.state.enemy {
            Some(e) => e,
            None => return,
        };
        let enemy_origin = host.body_origin(enemy);
        let enemy_velocity = host.velocity(enemy);
        let aim = grunt::army_aim(enemy_origin, enemy_velocity, self.origin);
        host.fire_bullets(
            self.entity,
            self.origin,
            self.current_yaw,
            aim,
            4,
            [0.1, 0.1, 0.0],
            4.0,
            Some(enemy),
        );
        host.emit_effect(&EffectSpawn {
            kind: "muzzleflash".to_string(),
            origin: self.origin,
            owner: Some(self.entity),
        });
    }

    /// `dogBite` (`grunt.ts`): close in, then bite inside 100.
    pub fn dog_bite<H: MonsterHost>(&mut self, host: &mut H) {
        let enemy = match self.state.enemy {
            Some(e) => e,
            None => return,
        };
        self.ai_dispatch(host, "charge", 10, None);
        if host.can_damage(enemy, self.entity) && self.distance(host.body_origin(enemy)) <= 100.0 {
            let damage = grunt::trooper_damage(host.random(), host.random(), host.random());
            host.deal_damage(enemy, self.entity, damage);
        }
    }

    /// `dogLeap` (`grunt.ts`): forward 300 + 200 up.
    pub fn dog_leap<H: MonsterHost>(&mut self, host: &mut H) {
        self.face(host);
        self.has_touch = true;
        let forward = self.forward();
        let velocity = grunt::dog_leap_velocity(forward);
        self.velocity = velocity;
        host.set_velocity(self.entity, velocity);
        self.movement_flags &= !512;
    }

    /// `monsterJumpTouch` (`monster-actions.ts`): airborne damage + landing.
    pub fn monster_jump_touch<H: MonsterHost>(&mut self, host: &mut H, other: u32) {
        if self.species == "dog" {
            self.dog_jump_touch(host, other);
            return;
        }
        let tar = self.species == "tarbaby";
        if host.health(self.entity) <= 0.0 {
            return;
        }
        let damageable = host.can_damage(other, self.entity);
        let same_class = host.classname(other) == self.classname;
        let gated = ma::jump_touch_gated(self.jump_attack_gate, self.source_item_start, tar);
        if ma::jump_touch_allowed(
            damageable,
            tar,
            same_class,
            gated,
            self.state.attack_finished,
            host.time(),
        ) {
            let speed = length(self.velocity);
            if ma::jump_touch_speed(speed) {
                let damage = ma::jump_touch_damage(tar, host.random());
                host.deal_damage(other, self.entity, damage);
                if tar {
                    host.play_sound(self.entity, "blob/hit1.wav");
                }
                if gated {
                    self.state.attack_finished = f(host.time() + ma::JUMP_TOUCH_COOLDOWN);
                }
            }
        } else if tar {
            host.play_sound(self.entity, "blob/land1.wav");
        }
        let check_bottom = host.check_bottom(self.entity);
        let grounded = host.is_grounded(self.entity);
        if let Some((frame, restore_step)) = ma::jump_touch_landing(check_bottom, grounded, tar) {
            self.has_touch = false;
            if restore_step {
                self.movement = "step".to_string();
            }
            self.next_frame = frame.to_string();
            self.delay(host, ma::JUMP_LAND_DELAY);
        }
    }

    /// `dogJumpTouch` (`grunt.ts`).
    pub fn dog_jump_touch<H: MonsterHost>(&mut self, host: &mut H, other: u32) {
        if host.health(self.entity) <= 0.0 {
            return;
        }
        let gated = grunt::dog_jump_touch_gated(self.jump_attack_gate, self.source_item_start);
        if grunt::dog_jump_touch_hit(
            host.can_damage(other, self.entity),
            gated,
            self.state.attack_finished,
            host.time(),
            length(self.velocity),
        ) {
            let damage = grunt::dog_jump_touch_damage(host.random());
            host.deal_damage(other, self.entity, damage);
            if gated {
                self.state.attack_finished = f(grunt::dog_jump_touch_cooldown(host.time()));
            }
        }
        if let Some(frame) = grunt::dog_jump_touch_landing(
            host.check_bottom(self.entity),
            host.is_grounded(self.entity),
        ) {
            self.has_touch = false;
            self.next_frame = frame.to_string();
            self.delay(host, grunt::DOG_JUMP_TOUCH_DELAY);
        }
    }

    /// One frame action (`monsterAction` + `gruntAction`).
    /// Mission-pack frame action dispatch: pack frame tables encode
    /// per-frame QC functions as `Action` ops (`{stem}:{frame}` for
    /// sequence-local thinks, bare names for shared helpers). Sequence
    /// thinks map onto the shared AI modes (stand/walk/run/charge via
    /// `movetogoal`); bespoke species actions (attacks, effects) are
    /// the live-layer remainder and currently no-op.
    fn pack_action<H: MonsterHost>(&mut self, host: &mut H, name: &str) {
        let base = name.rsplit(':').next().unwrap_or(name);
        let (callee, arg) = match base.split_once('(') {
            Some((callee, rest)) => (
                callee,
                rest.trim_end_matches(')').parse::<i32>().unwrap_or(0),
            ),
            None => (base, 0),
        };
        if callee == "movetogoal" || callee.ends_with("_move") {
            self.ai_dispatch(host, "charge", arg, None);
        } else if callee == "dragon_fireball" {
            // Rogue dragon lavaball volley toward the enemy body.
            if let Some(enemy) = self.state.enemy {
                let target = host.body_origin(enemy);
                let forward = self.forward();
                let origin = [
                    self.origin[0] + forward[0] * 24.0,
                    self.origin[1] + forward[1] * 24.0,
                    self.origin[2] + 32.0,
                ];
                let direction = normalize(vsub(target, origin));
                host.spawn_missile(&MissileSpawn {
                    classname: "chthon_lavaball".to_string(),
                    model: "progs/lavaball.mdl".to_string(),
                    owner: self.entity,
                    origin,
                    velocity: [
                        direction[0] * 300.0,
                        direction[1] * 300.0,
                        direction[2] * 300.0,
                    ],
                    lifetime: ma::BOSS_MISSILE_LIFETIME,
                    angular: ma::BOSS_MISSILE_ANGULAR,
                    projectile: "rocket".to_string(),
                });
            }
        } else if callee == "armagon_launch_laser" {
            if let Some(enemy) = self.state.enemy {
                let target = host.body_origin(enemy);
                let forward = self.forward();
                let right = yaw_right(self.current_yaw);
                let muzzle = [
                    self.origin[0] + forward[0] * 24.0 + right[0] * f(arg as f64),
                    self.origin[1] + forward[1] * 24.0 + right[1] * f(arg as f64),
                    self.origin[2] + 32.0,
                ];
                let direction = normalize(vsub(target, muzzle));
                self.launch_laser(host, muzzle, direction, arg != 0);
            }
        } else if callee.contains("gremlin_nail") {
            if let Some(enemy) = self.state.enemy {
                let target = host.body_origin(enemy);
                let forward = self.forward();
                let origin = [
                    self.origin[0] + forward[0] * 16.0,
                    self.origin[1] + forward[1] * 16.0,
                    self.origin[2] + 24.0,
                ];
                let direction = normalize(vsub(target, origin));
                self.launch_spike(
                    host,
                    origin,
                    [
                        direction[0] * 600.0,
                        direction[1] * 600.0,
                        direction[2] * 600.0,
                    ],
                    "spike",
                );
            }
        } else if callee.contains("gremlin_laser") || callee == "Gremlin_FireLightningGun" {
            if let Some(enemy) = self.state.enemy {
                let target = host.body_origin(enemy);
                let forward = self.forward();
                let muzzle = [
                    self.origin[0] + forward[0] * 16.0,
                    self.origin[1] + forward[1] * 16.0,
                    self.origin[2] + 24.0,
                ];
                let direction = normalize(vsub(target, muzzle));
                self.launch_laser(host, muzzle, direction, false);
            }
        } else if callee.contains("stand") {
            self.ai_dispatch(host, "stand", 0, None);
        } else if callee.contains("walk") {
            self.ai_dispatch(host, "walk", if arg != 0 { arg } else { 4 }, None);
        } else if callee.contains("run") {
            self.ai_dispatch(host, "run", if arg != 0 { arg } else { 8 }, None);
        }
    }

    pub fn monster_action<H: MonsterHost>(
        &mut self,
        host: &mut H,
        name: &str,
        edition_classic: bool,
    ) {
        let actions = grunt::grunt_frame_actions(name);
        if !actions.is_empty() {
            for action in actions {
                match *action {
                    "army_fire" => {
                        self.face(host);
                        self.army_fire(host);
                    }
                    "army_refire" => {
                        if ma::enf_refire(
                            self.skill as i64,
                            self.state.refired,
                            self.has_line_of_sight(host),
                        ) {
                            self.state.refired = true;
                            self.next_frame = "army_atk1".to_string();
                        }
                    }
                    "drop_shells" => {
                        if !self.suppress_backpacks {
                            self.drop_backpack(host, 5, 0, 0, 0);
                        }
                    }
                    "walk_back" => {
                        if let Some(dist) = grunt::grunt_frame_walk(name) {
                            let yaw = self.current_yaw + 180.0;
                            host.walk_move(self.entity, yaw, dist as i32);
                        }
                    }
                    "dog_bite" => self.dog_bite(host),
                    "dog_leap" => self.dog_leap(host),
                    _ => {}
                }
            }
            return;
        }
        if self.spec_override.is_some() {
            self.pack_action(host, name);
            return;
        }
        if let Some(offset) = ma::knight_offset(name) {
            self.hellknight_shot(host, offset, edition_classic);
            return;
        }
        if name.starts_with("boss_idle") || name.starts_with("boss_missile") {
            if name == "boss_idle1" {
                if let Some(e) = self.state.enemy {
                    if host.health(e) > 0.0 {
                        self.play(host, "boss_missile1", edition_classic).ok();
                        return;
                    }
                }
            }
            if name == "boss_missile9" {
                self.boss_missile(host, ma::BOSS_MISSILE_OFFSET_A);
                return;
            }
            if name == "boss_missile20" {
                self.boss_missile(host, ma::BOSS_MISSILE_OFFSET_B);
                return;
            }
            self.boss_face(host);
            return;
        }
        match name {
            "knight_runatk1" => {
                let roll = host.random();
                host.play_sound(
                    self.entity,
                    if roll > 0.5 {
                        "knight/sword2.wav"
                    } else {
                        "knight/sword1.wav"
                    },
                );
                self.ai_dispatch(host, "charge", 20, None);
            }
            "enf_atk6" | "enf_atk10" => {
                let target = match self.state.enemy {
                    Some(e) => host.body_origin(e),
                    None => return,
                };
                host.emit_effect(&EffectSpawn {
                    kind: "muzzleflash".to_string(),
                    origin: self.origin,
                    owner: Some(self.entity),
                });
                host.play_sound(self.entity, "enforcer/enfire.wav");
                let forward = self.forward();
                let right = self.right();
                let muzzle = ma::enf_muzzle(self.origin, forward, right);
                self.launch_laser(host, muzzle, vsub(target, self.origin), false);
                if self.bloody_nightmare {
                    let side = ma::enf_alt_side(self.ammo_shells);
                    let dir = normalize(vsub(target, self.origin));
                    let alt_dir = [
                        dir[0] + right[0] * side,
                        dir[1] + right[1] * side,
                        dir[2] + right[2] * side,
                    ];
                    self.launch_laser(host, muzzle, alt_dir, true);
                    self.ammo_shells = ma::enf_alt_shells(self.ammo_shells);
                }
            }
            "enf_atk14" => {
                if ma::enf_refire(
                    self.skill as i64,
                    self.state.refired,
                    self.has_line_of_sight(host),
                ) {
                    self.state.refired = true;
                    self.next_frame = "enf_atk1".to_string();
                }
            }
            "enf_die3" | "enf_fdie3" => {
                if !self.suppress_backpacks {
                    self.drop_backpack(host, 0, 0, 0, 5);
                }
            }
            "demon1_jump4" => self.jump(host, false),
            "demon1_jump10" => self.delay(host, ma::DEMON_JUMP_DELAY),
            "demon1_atta5" | "demon1_atta11" => {
                self.face(host);
                host.walk_move(self.entity, self.ideal_yaw, 12);
                if let Some(enemy) = self.state.enemy {
                    let target = host.body_origin(enemy);
                    if self.distance(target) <= 100.0 && host.can_damage(enemy, self.entity) {
                        host.play_sound(self.entity, "demon/dhit2.wav");
                        let damage = ma::demon_melee_damage(host.random());
                        host.deal_damage(enemy, self.entity, damage);
                        self.meat(host, if name == "demon1_atta5" { 200 } else { -200 });
                    }
                }
            }
            "ogre_swing5" | "ogre_swing6" | "ogre_swing7" | "ogre_swing8" | "ogre_swing9"
            | "ogre_swing10" | "ogre_swing11" => {
                self.chainsaw(host, ma::ogre_swing_side(name));
                self.current_yaw = f(self.current_yaw + ma::ogre_swing_yaw(host.random()));
            }
            "ogre_smash6" | "ogre_smash7" | "ogre_smash8" | "ogre_smash9" => self.chainsaw(host, 0),
            "ogre_smash10" => self.chainsaw(host, ma::ogre_smash_side(name)),
            "ogre_smash11" => {
                self.chainsaw(host, 0);
                let roll = host.random();
                self.delay(host, ma::ogre_smash_delay(roll));
            }
            "ogre_nail4" => self.launch_ogre_grenade(host),
            "ogre_die3" | "ogre_bdie3" => {
                if !self.suppress_backpacks {
                    self.drop_backpack(host, 0, 0, 2, 0);
                }
            }
            "hknight_walk1" => {
                if ma::hknight_idle_hum(host.random()) {
                    host.play_sound(self.entity, "hknight/idle.wav");
                }
                self.ai_dispatch(host, "walk", 2, None);
            }
            "hknight_run1" => {
                if ma::hknight_idle_hum(host.random()) {
                    host.play_sound(self.entity, "hknight/idle.wav");
                }
                self.ai_dispatch(host, "run", 20, None);
                let target = self.state.enemy.map(|e| host.body_origin(e));
                if let Some(t) = target {
                    let dz = (self.origin[2] - t[2]).abs();
                    if ma::hknight_charge_gate(
                        self.has_line_of_sight(host),
                        host.time(),
                        self.state.attack_finished,
                        dz,
                        self.distance(t),
                    ) {
                        self.attack_finished(2.0, host.time(), self.edition_rerelease, self.skill);
                        self.play(host, "hknight_char_a1", edition_classic).ok();
                    }
                }
            }
            "hknight_char_b1" => {
                if ma::hknight_char_expired(host.time(), self.state.attack_finished) {
                    self.attack_finished(3.0, host.time(), self.edition_rerelease, self.skill);
                    self.play(host, "hknight_run1", edition_classic).ok();
                } else {
                    let roll = host.random();
                    host.play_sound(
                        self.entity,
                        if roll > 0.5 {
                            "knight/sword2.wav"
                        } else {
                            "knight/sword1.wav"
                        },
                    );
                }
                self.ai_dispatch(host, "charge", 23, None);
                self.ai_dispatch(host, "melee", 0, None);
            }
            "sham_smash10" => {
                self.ai_dispatch(host, "charge", 0, None);
                if let Some(enemy) = self.state.enemy {
                    if self.distance(host.body_origin(enemy)) <= 100.0
                        && host.can_damage(enemy, self.entity)
                    {
                        self.melee(host, 100.0, 40.0, 3);
                        host.play_sound(self.entity, "shambler/smack.wav");
                        for _ in 0..2 {
                            let right = self.right();
                            let forward = self.forward();
                            let origin = [
                                self.origin[0] + forward[0] * 16.0,
                                self.origin[1] + forward[1] * 16.0,
                                self.origin[2] + forward[2] * 16.0,
                            ];
                            let base = ma::meat_velocity(right, 1, host.random());
                            let velocity = [base[0], base[1], proj::meat_z(base[2], host.random())];
                            let spray = MeatSpray { origin, velocity };
                            self.meat_sprays.push(spray.clone());
                            host.spawn_missile(&MissileSpawn {
                                classname: "meat_spray".to_string(),
                                model: "progs/zom_gib.mdl".to_string(),
                                owner: self.entity,
                                origin: spray.origin,
                                velocity: spray.velocity,
                                lifetime: proj::MEAT_SPRAY_LIFETIME,
                                angular: proj::MEAT_SPRAY_ANGULAR,
                                projectile: "none".to_string(),
                            });
                        }
                    }
                }
            }
            "sham_swingl7" | "sham_swingr7" => {
                self.ai_dispatch(host, "charge", 10, None);
                if let Some(enemy) = self.state.enemy {
                    if self.distance(host.body_origin(enemy)) <= 100.0 {
                        self.melee(host, 100.0, 20.0, 3);
                        host.play_sound(self.entity, "shambler/smack.wav");
                        self.meat(host, if name == "sham_swingl7" { 250 } else { -250 });
                    }
                }
            }
            "sham_swingl9" => {
                if ma::sham_cross(host.random()) {
                    self.next_frame = "sham_swingr1".to_string();
                }
            }
            "sham_swingr9" => {
                if ma::sham_cross(host.random()) {
                    self.next_frame = "sham_swingl1".to_string();
                }
            }
            "sham_magic3" => {
                self.delay(host, ma::SHAM_MAGIC_DELAY);
                host.emit_effect(&EffectSpawn {
                    kind: "muzzleflash".to_string(),
                    origin: self.origin,
                    owner: Some(self.entity),
                });
                self.face(host);
                let spawn = ShamblerLightSpawn {
                    classname: "shambler_light".to_string(),
                    model: "progs/s_light.mdl".to_string(),
                    owner: self.entity,
                    origin: self.origin,
                    angles: host.body_angles(self.entity),
                    lifetime: ma::SHAM_LIGHT_DELAY,
                };
                if let Some(light) = host.spawn_shambler_light(&spawn) {
                    self.light_owner = Some(light);
                }
            }
            "sham_magic4" | "sham_magic5" => {
                host.emit_effect(&EffectSpawn {
                    kind: "muzzleflash".to_string(),
                    origin: self.origin,
                    owner: Some(self.entity),
                });
                if let Some(light) = self.light_owner {
                    host.set_shambler_light_frame(light, if name == "sham_magic4" { 1 } else { 2 });
                }
            }
            "sham_magic6" => {
                if let Some(light) = self.light_owner.take() {
                    host.remove_entity(light);
                }
                self.cast_lightning(host);
                host.play_sound(self.entity, "shambler/sboom.wav");
            }
            "sham_magic9" | "sham_magic10" => self.cast_lightning(host),
            "wiz_walk1" | "wiz_run1" | "wiz_side1" => {
                let roll = host.random() * 5.0;
                if self.idle_until < host.time() {
                    self.idle_until = f(host.time() + ma::WIZ_IDLE_DELAY);
                    let (w1, w2) = ma::wiz_idle_sounds(roll);
                    if w1 {
                        host.play_sound(self.entity, "wizard/widle1.wav");
                    }
                    if w2 {
                        host.play_sound(self.entity, "wizard/widle2.wav");
                    }
                }
            }
            "wiz_fast1" => self.wizard_fast(host),
            "wiz_fast10" => {
                self.attack_finished(2.0, host.time(), self.edition_rerelease, self.skill);
                let target = self.state.enemy.map(|e| host.body_origin(e));
                let slide = target
                    .map(|t| ma::wiz_slide(self.distance(t), self.has_line_of_sight(host)))
                    .unwrap_or(false);
                self.sliding = slide;
                self.next_frame = if slide {
                    "wiz_side1".to_string()
                } else {
                    "wiz_run1".to_string()
                };
            }
            "wiz_death1" => {
                let velocity = ma::wiz_death_velocity(host.random(), host.random(), host.random());
                self.velocity = velocity;
                host.set_velocity(self.entity, velocity);
                host.play_sound(self.entity, "wizard/wdeath.wav");
            }
            "shal_attack9" => self.launch_vore_ball(host),
            "tbaby_fly4" => {
                self.counter += 1;
                if ma::tbaby_fly_should_jump(self.counter as i64) {
                    self.play(host, "tbaby_jump5", edition_classic).ok();
                }
            }
            "tbaby_jump5" => self.jump(host, true),
            "tbaby_die1" => {
                self.damageable = false;
            }
            "tbaby_die2" => {
                host.radius_damage(self.entity, self.entity, ma::TARB_DEATH_RADIUS as f64);
                host.play_sound(self.entity, "blob/death1.wav");
                let velocity = host.velocity(self.entity);
                let back = normalize(velocity);
                let origin = [
                    self.origin[0] - back[0] * 8.0,
                    self.origin[1] - back[1] * 8.0,
                    self.origin[2] - back[2] * 8.0,
                ];
                host.emit_effect(&EffectSpawn {
                    kind: "tar-explosion".to_string(),
                    origin,
                    owner: Some(self.entity),
                });
                host.remove_entity(self.entity);
            }
            "f_attack3" | "f_attack9" | "f_attack15" => {
                if let Some(enemy) = self.state.enemy {
                    if self.distance(host.body_origin(enemy)) <= ma::FISH_BITE_RANGE {
                        host.play_sound(self.entity, "fish/bite.wav");
                        self.melee(host, 60.0, 3.0, 2);
                    }
                }
            }
            "zombie_cruc2" | "zombie_cruc3" | "zombie_cruc4" | "zombie_cruc5" | "zombie_cruc6" => {
                let roll = host.random();
                self.delay(host, ma::zombie_cruc_delay(roll));
            }
            "zombie_run1" => {
                self.in_pain = 0;
            }
            "zombie_atta13" | "zombie_attb14" | "zombie_attc12" => {
                if let Some(offset) = ma::zombie_grenade_offset(name) {
                    self.launch_zombie_grenade(host, offset);
                }
            }
            "zombie_paine1" => {
                host.set_health(self.entity, 60);
            }
            "zombie_paine11" => {
                host.set_health(self.entity, 60);
                self.delay(host, ma::ZOMBIE_PAIN_DELAY);
            }
            "zombie_paine12" => {
                host.set_health(self.entity, 60);
                host.play_sound(self.entity, "zombie/z_idle.wav");
                if !host.walk_move(self.entity, 0.0, 0) {
                    self.next_frame = "zombie_paine11".to_string();
                }
            }
            "boss_death9" => {
                host.emit_effect(&EffectSpawn {
                    kind: "lava-splash".to_string(),
                    origin: self.origin,
                    owner: Some(self.entity),
                });
            }
            "boss_death10" => {
                self.count_kill(host);
                host.remove_entity(self.entity);
            }
            "old_thrash15" => {
                self.counter += 1;
                if ma::old_thrash_reenter(self.counter as i64) {
                    self.next_frame = "old_thrash1".to_string();
                }
            }
            "old_thrash20" => {
                self.finish_finale_pending = true;
            }
            other => panic!("Q1 frame action is not implemented: {other}"),
        }
    }

    /// Species melee attack frame (`BaseMonster::meleeAttack`): plays it.
    pub fn melee_attack(&mut self, host: &mut impl MonsterHost) -> Option<String> {
        let name = match self.species.as_str() {
            "knight" => {
                let dist = self
                    .state
                    .enemy
                    .map(|e| self.range_to(host.body_origin(e)))
                    .unwrap_or(f64::INFINITY);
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
                if c > 0.6 || host.health(self.entity) == 600.0 {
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
        let classic = !self.edition_rerelease;
        self.play(host, &name, classic).ok();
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
pub fn set_monster_route<H: MonsterHost>(
    monster: &mut MonsterDriver,
    host: &mut H,
    goal: Option<u32>,
    pause_until: f64,
) {
    monster.state.pause_until = pause_until;
    monster.update_route(host, goal);
    if let Some(g) = goal {
        let target = host.body_origin(g);
        monster.ideal_yaw = yaw_for(vsub(target, monster.origin));
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn mg3_and_dopa_suppress_monster_backpack_drops() {
        let base_army = MonsterDriver::new(1, "monster_army", [0.0; 3], "base").unwrap();
        assert!(!base_army.suppress_backpacks);
        let mg3_army = MonsterDriver::new(2, "monster_army", [0.0; 3], "mg3").unwrap();
        assert!(mg3_army.suppress_backpacks);
        let dopa_ogre = MonsterDriver::new(3, "monster_ogre", [0.0; 3], "dopa").unwrap();
        assert!(dopa_ogre.suppress_backpacks);
    }
}
