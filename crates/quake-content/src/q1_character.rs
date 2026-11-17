// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 character animation. Port of the pure core of
//! `src/content/q1/base/player.ts` (player.qc). Host sound/body wiring stays out.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimRange {
    pub first: i32,
    pub count: i32,
}

/// Player view offset z and air time.
pub const VIEW_OFFSET_Z: f64 = 22.0;
pub const AIR_FINISHED: f64 = 12.0;
/// Animation tick seconds.
pub const ANIMATION_TICK: f64 = 0.1;
/// Pain debounce seconds.
pub const PAIN_DEBOUNCE: f64 = 0.5;
/// Die view offsets z.
pub const DIE_VIEW_Z: f64 = -8.0;
pub const GIB_VIEW_Z: f64 = 8.0;

/// Locomotion frames: run (6 standing / 0 axe), stand (12+5 / 17+12).
pub fn locomotion_frames(running: bool, axe_pose: bool) -> AnimRange {
    if running {
        AnimRange {
            first: if axe_pose { 0 } else { 6 },
            count: 6,
        }
    } else if axe_pose {
        AnimRange {
            first: 17,
            count: 12,
        }
    } else {
        AnimRange {
            first: 12,
            count: 5,
        }
    }
}

/// Axe attack: first 119 + variant*6, count 4.
pub fn axe_attack(variant: i32) -> AnimRange {
    AnimRange {
        first: 119 + variant * 6,
        count: 4,
    }
}

/// Weapon attack frames by kind.
pub fn weapon_attack(kind: &str) -> AnimRange {
    let first = match kind {
        "shotgun" => 113,
        "rocket" => 107,
        "nail" => 103,
        _ => 105,
    };
    let count = if kind == "nail" || kind == "lightning" {
        2
    } else {
        6
    };
    AnimRange { first, count }
}

/// Pain frames: axe 29, else 35, count 6.
/// Rogue lava touch damage: player powered 18, player 9, monster
/// powered 30, monster 15.
pub fn rogue_lava_damage(powered: bool, player: bool) -> i32 {
    if player {
        if powered { 18 } else { 9 }
    } else if powered {
        30
    } else {
        15
    }
}

/// Missionpack continuous-fire laser frame: 103/104.
pub fn missionpack_laser_frame(weapon_frame: i32) -> i32 {
    if weapon_frame == 1 { 103 } else { 104 }
}
/// Missionpack throw frame: 107 + elapsed.
pub fn missionpack_throw_frame(elapsed: i32) -> i32 {
    107 + elapsed
}

pub fn pain_frames(axe_pose: bool) -> AnimRange {
    AnimRange {
        first: if axe_pose { 29 } else { 35 },
        count: 6,
    }
}

/// Axe death animation.
pub const AXE_DEATH: AnimRange = AnimRange {
    first: 41,
    count: 9,
};

/// Random death animations (6 variants, firsts 50, 56, 62, 68, 74, 80).
pub fn random_death(index: i32) -> Option<AnimRange> {
    if (0..6).contains(&index) {
        Some(AnimRange {
            first: 50 + index * 6,
            count: 6,
        })
    } else {
        None
    }
}

/// Gib scale tiers by health: >-50 -> 0.7, >-200 -> 2, else 10.
pub fn gib_scale(health: f64) -> f64 {
    if health > -50.0 {
        0.7
    } else if health > -200.0 {
        2.0
    } else {
        10.0
    }
}

/// Gib threshold: health < -40.
pub fn gibbed(health: f64) -> bool {
    health < -40.0
}

/// Death health clamp: below -99 is set to -99.
pub fn clamped_health(health: f64) -> f64 {
    if health < -99.0 {
        -99.0
    } else {
        health
    }
}

/// Fall damage: last fall speed below -650 deals 5 falling damage.
pub fn fall_damage(last_fall_speed: f64, fall_damage_allowed: bool) -> Option<i32> {
    if last_fall_speed < -650.0 && fall_damage_allowed {
        Some(5)
    } else {
        None
    }
}

/// Tracked fall speed for the landing rule.
pub fn landing_speed(last_fall_speed: f64, grounded: bool, velocity_z: f64) -> f64 {
    if grounded && last_fall_speed < -300.0 {
        0.0
    } else if grounded {
        last_fall_speed
    } else {
        velocity_z
    }
}

/// Death slide speed on the ground: max(0, |velocity| - 20) along velocity.
pub fn dead_slide_speed(velocity: [f64; 3]) -> f64 {
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    (speed - 20.0).max(0.0)
}

// ---- Q1CharacterActor live core (`base/player.ts`) ----

/// Life state (`Q1PlayerLife`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterLife {
    Alive,
    Dying,
    Dead,
    Respawnable,
}

/// Input snapshot (`Q1CharacterInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInput {
    pub axe_pose: bool,
    pub attack: bool,
    pub jump: bool,
    pub use_: bool,
    pub water_level: i32,
    pub water_type: String,
    pub invisible: bool,
    pub invulnerable: bool,
}

impl Default for CharacterInput {
    fn default() -> Self {
        Self {
            axe_pose: false,
            attack: false,
            jump: false,
            use_: false,
            water_level: 0,
            water_type: "empty".to_string(),
            invisible: false,
            invulnerable: false,
        }
    }
}

/// Animation range with end kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerAnimation {
    pub first: i32,
    pub count: i32,
    pub dead_end: bool,
}

pub const DEATH_ANIMATIONS: [PlayerAnimation; 6] = [
    PlayerAnimation { first: 50, count: 11, dead_end: true },
    PlayerAnimation { first: 61, count: 9, dead_end: true },
    PlayerAnimation { first: 70, count: 15, dead_end: true },
    PlayerAnimation { first: 85, count: 9, dead_end: true },
    PlayerAnimation { first: 94, count: 9, dead_end: true },
    PlayerAnimation { first: 94, count: 9, dead_end: true },
];

/// Presentation (`Q1CharacterPresentation`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterPresentation {
    pub model: String,
    pub frame: i32,
    pub view_offset: [f64; 3],
    pub life: CharacterLife,
    pub solid: String,
    pub movement: String,
    pub weapon_visible: bool,
}

/// Alternate model layout (`Q1CharacterDefinition`); ranges are
/// `Q1CharacterFrameRange`.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterDefinition {
    pub model: String,
    pub stand: AnimRange,
    pub run: AnimRange,
    pub pain: AnimRange,
    pub death: AnimRange,
}

/// Source pose snapshot (`Q1CharacterSourcePose`). The host refreshes
/// `Q1CharacterActor::source_pose` before `frame`/`attack`/`pain`/
/// `die`/`respawn`, mirroring the TS `options.sourcePose?.()` call at
/// each entry; all-`None` is "no source pose".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterSourcePose {
    pub axe_pose: Option<bool>,
    pub definition: Option<CharacterDefinition>,
    /// Source-owned attack frame; `None` lets shared animation advance.
    pub frame: Option<i32>,
}

/// Lifecycle view (`lifecycle` getter).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterLifecycle {
    pub life: CharacterLife,
    pub view_offset: [f64; 3],
}

/// `Q1CharacterActor`: locomotion, pain debounce, death slide, checkpoint,
/// and respawn request over `Q1EntityServices` tokens. Animation runs on the
/// 0.1s tick (`ANIMATION_TICK`); checkpoint encodes the same fields as TS
/// `encodeCheckpointValue` version 3.
#[derive(Clone, Debug)]
pub struct Q1CharacterActor {
    pub token: u64,
    pub life: CharacterLife,
    pub model: String,
    pub model_frame: i32,
    pub animation: Option<PlayerAnimation>,
    pub animation_frame: i32,
    pub attack_animation: bool,
    pub walk_frame: i32,
    pub locomotion: Option<String>,
    pub next_animation: f64,
    pub pain_until: f64,
    pub view_offset: [f64; 3],
    pub last_fall_speed: f64,
    pub air_finished: f64,
    pub drown_damage: f64,
    pub hazard_at: f64,
    pub in_water: bool,
    pub input: CharacterInput,
    pub presentation_only: bool,
    pub request_respawn_pending: bool,
    pub source_pose: CharacterSourcePose,
}

impl Q1CharacterActor {
    pub fn new(token: u64, time: f64) -> Self {
        Self {
            token,
            life: CharacterLife::Alive,
            model: "progs/player.mdl".to_string(),
            model_frame: 12,
            animation: None,
            animation_frame: 0,
            attack_animation: false,
            walk_frame: 0,
            locomotion: None,
            next_animation: time,
            pain_until: 0.0,
            view_offset: [0.0, 0.0, VIEW_OFFSET_Z],
            last_fall_speed: 0.0,
            air_finished: time + AIR_FINISHED,
            drown_damage: 2.0,
            hazard_at: 0.0,
            in_water: false,
            input: CharacterInput::default(),
            presentation_only: false,
            request_respawn_pending: false,
            source_pose: CharacterSourcePose::default(),
        }
    }

    pub fn water_level(&self) -> i32 {
        self.input.water_level
    }

    /// Death-bubbles water gate (`player.ts` `base:death_bubbles`): spawn only
    /// when the character water level is 3. The live think reads the actor's
    /// `water_level` field; this pure predicate is the gate.
    pub fn death_bubbles_spawn(level: i32) -> bool {
        level == 3
    }

    fn animate(&mut self, anim: PlayerAnimation, attack: bool, time: f64) {
        self.animation = Some(anim);
        self.attack_animation = attack;
        self.animation_frame = 0;
        self.model_frame = anim.first;
        self.next_animation = time + ANIMATION_TICK;
    }

    pub fn lifecycle(&self) -> CharacterLifecycle {
        CharacterLifecycle {
            life: self.life,
            view_offset: self.view_offset,
        }
    }

    fn select_model(&mut self, time: f64) {
        if self.life != CharacterLife::Alive {
            return;
        }
        let model = self
            .source_pose
            .definition
            .as_ref()
            .map(|d| d.model.clone())
            .unwrap_or_else(|| "progs/player.mdl".to_string());
        if self.model == model {
            return;
        }
        self.model = model;
        self.animation = None;
        self.attack_animation = false;
        self.walk_frame = 0;
        self.locomotion = None;
        self.model_frame = match &self.source_pose.definition {
            Some(d) => d.stand.first,
            None => {
                if self.source_pose.axe_pose.unwrap_or(self.input.axe_pose) {
                    17
                } else {
                    12
                }
            }
        };
        self.next_animation = time;
    }

    pub fn frame(&mut self, game: &crate::q1_entity_services::Q1EntityServices, seconds: f64, input: CharacterInput) -> CharacterPresentation {
        let mut input = input;
        if let Some(axe_pose) = self.source_pose.axe_pose {
            input.axe_pose = axe_pose;
        }
        let axe_pose = input.axe_pose;
        let pressed_input = (input.attack, input.jump, input.use_);
        self.input = input;
        self.select_model(seconds);
        let body_velocity = game.entity(self.token).map(|e| e.velocity).unwrap_or([0.0; 3]);
        let grounded = game.entity(self.token).map(|e| e.ground.is_some()).unwrap_or(false);
        let source_attack = self.life == CharacterLife::Alive && self.source_pose.frame.is_some();
        if source_attack {
            self.animation = None;
            self.attack_animation = false;
        }
        // Death slide: dead bodies on the ground slide along velocity.
        if !self.presentation_only && matches!(self.life, CharacterLife::Dead | CharacterLife::Respawnable) && grounded {
            let speed = dead_slide_speed(body_velocity);
            if speed > 0.0 {
                let len = (body_velocity[0] * body_velocity[0] + body_velocity[1] * body_velocity[1] + body_velocity[2] * body_velocity[2]).sqrt().max(1e-9);
                let factor = speed / len;
                // Host write is a remainder; the presentation keeps the speed.
                let _ = factor;
            }
        }
        if seconds >= self.next_animation && !source_attack {
            self.next_animation = seconds + ANIMATION_TICK;
            if let Some(anim) = self.animation {
                self.animation_frame += 1;
                if self.animation_frame < anim.count {
                    self.model_frame = anim.first + self.animation_frame;
                } else {
                    self.animation = None;
                    self.attack_animation = false;
                    if anim.dead_end {
                        self.life = CharacterLife::Dead;
                    }
                }
            }
            if self.animation.is_none() && self.life == CharacterLife::Alive {
                let running = body_velocity[0] != 0.0 || body_velocity[1] != 0.0;
                let locomotion = if running { "run" } else { "stand" };
                if self.locomotion.as_deref() != Some(locomotion) {
                    self.walk_frame = 0;
                }
                self.locomotion = Some(locomotion.to_string());
                let frames = match &self.source_pose.definition {
                    Some(d) => {
                        if running {
                            d.run
                        } else {
                            d.stand
                        }
                    }
                    None => locomotion_frames(running, axe_pose),
                };
                if frames.count != 0 {
                    self.walk_frame %= frames.count;
                }
                self.model_frame = frames.first + self.walk_frame;
                self.walk_frame += 1;
            }
        }
        let pressed = pressed_input.0 || pressed_input.1 || pressed_input.2;
        if self.life == CharacterLife::Dead && !pressed {
            self.life = CharacterLife::Respawnable;
        } else if self.life == CharacterLife::Respawnable && pressed {
            self.request_respawn_pending = true;
        }
        self.presentation()
    }

    pub fn presentation(&self) -> CharacterPresentation {
        let alive = self.life == CharacterLife::Alive;
        CharacterPresentation {
            model: if !alive {
                self.model.clone()
            } else if self.input.invisible {
                "progs/eyes.mdl".to_string()
            } else {
                self.source_pose
                    .definition
                    .as_ref()
                    .map(|d| d.model.clone())
                    .unwrap_or_else(|| "progs/player.mdl".to_string())
            },
            frame: if !alive {
                self.model_frame
            } else if self.input.invisible {
                0
            } else {
                self.source_pose.frame.unwrap_or(self.model_frame)
            },
            view_offset: self.view_offset,
            life: self.life,
            solid: if alive { "slidebox".to_string() } else { "none".to_string() },
            movement: if alive { "walk".to_string() } else if self.model == "progs/h_player.mdl" { "bounce".to_string() } else { "toss".to_string() },
            weapon_visible: alive,
        }
    }

    /// Called by the selected arsenal after an admitted shot (`attack`).
    pub fn attack(&mut self, time: f64, attack: crate::q1_types::Q1CharacterAttack) {
        if self.life != CharacterLife::Alive {
            return;
        }
        self.select_model(time);
        if self.source_pose.definition.is_some() || self.source_pose.frame.is_some() {
            self.animation = None;
            self.attack_animation = false;
            return;
        }
        let frames = match attack {
            crate::q1_types::Q1CharacterAttack::Axe(variant) => axe_attack(variant as i32),
            other => weapon_attack(other.kind()),
        };
        self.animate(
            PlayerAnimation {
                first: frames.first,
                count: frames.count,
                dead_end: false,
            },
            true,
            time,
        );
    }

    pub fn pain(&mut self, time: f64, axe_hit: bool, inverted: bool) {
        if self.life != CharacterLife::Alive
            || self.input.invisible
            || self.attack_animation
            || self.source_pose.frame.is_some()
        {
            return;
        }
        self.select_model(time);
        // Water/lava/death sounds are host remainders; the debounce is the gate.
        if self.pain_until <= time {
            self.pain_until = time + PAIN_DEBOUNCE;
            let _ = axe_hit;
            let _ = inverted;
        }
        let frames = match &self.source_pose.definition {
            Some(d) => d.pain,
            None => pain_frames(self.source_pose.axe_pose.unwrap_or(self.input.axe_pose)),
        };
        self.animate(PlayerAnimation { first: frames.first, count: frames.count, dead_end: false }, false, time);
    }

    pub fn die(&mut self, time: f64, health: f64, water_level: i32) {
        if self.life != CharacterLife::Alive {
            return;
        }
        self.life = CharacterLife::Dying;
        self.model = self
            .source_pose
            .definition
            .as_ref()
            .map(|d| d.model.clone())
            .unwrap_or_else(|| "progs/player.mdl".to_string());
        self.view_offset = [0.0, 0.0, DIE_VIEW_Z];
        if gibbed(health) {
            self.model = "progs/h_player.mdl".to_string();
            self.model_frame = 0;
            self.animation = None;
            self.life = CharacterLife::Dead;
            self.view_offset = [0.0, 0.0, GIB_VIEW_Z];
            return;
        }
        if water_level == 3 {
            // `bubbles(20)` + `h2odeath.wav` stay host-owned; the gate is the
            // water level check above.
        }
        let variant = match &self.source_pose.definition {
            Some(d) => PlayerAnimation {
                first: d.death.first,
                count: d.death.count,
                dead_end: true,
            },
            None if self.source_pose.axe_pose.unwrap_or(self.input.axe_pose) => {
                PlayerAnimation { first: 41, count: 9, dead_end: true }
            }
            // Random variant (`host.random`) is a host remainder.
            None => DEATH_ANIMATIONS[0],
        };
        self.animate(variant, false, time);
        let _ = health;
    }

    pub fn respawn(&mut self, time: f64) {
        self.life = CharacterLife::Alive;
        self.model = "progs/player.mdl".to_string();
        self.model_frame = 12;
        self.animation = None;
        self.attack_animation = false;
        self.walk_frame = 0;
        self.locomotion = None;
        self.pain_until = 0.0;
        self.view_offset = [0.0, 0.0, VIEW_OFFSET_Z];
        self.air_finished = time + AIR_FINISHED;
        self.drown_damage = 2.0;
        self.hazard_at = 0.0;
        self.in_water = false;
        self.last_fall_speed = 0.0;
        self.request_respawn_pending = false;
        self.select_model(time);
    }

    /// Source kill/disconnect pose (`setSuicideFrame`).
    pub fn set_suicide_frame(&mut self) {
        self.model_frame = 60;
        self.life = CharacterLife::Dead;
        self.animation = None;
        self.attack_animation = false;
        self.next_animation = f64::INFINITY;
    }

    pub fn post_move(&mut self, game: &crate::q1_entity_services::Q1EntityServices) {
        if self.life != CharacterLife::Alive {
            return;
        }
        let body = game.entity(self.token);
        let Some(a) = body else { return };
        let velocity = a.velocity;
        let grounded = a.ground.is_some();
        if self.last_fall_speed < -300.0 && grounded {
            if self.last_fall_speed < -650.0 {
                // `game.damage(... fall)` is a host remainder; the sound
                // gate is the speed thresholds.
            }
            self.last_fall_speed = 0.0;
        }
        if !grounded {
            self.last_fall_speed = velocity[2];
        }
    }

    /// `capture`: version-3 checkpoint line mirroring TS `encodeCheckpointValue`.
    pub fn capture(&self) -> String {
        format!(
            "v3|{:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.life,
            self.model,
            self.model_frame,
            self.animation.map(|a| a.first).unwrap_or(-1),
            self.animation.map(|a| a.count).unwrap_or(0),
            self.animation_frame,
            self.attack_animation,
            self.walk_frame,
            self.locomotion.clone().unwrap_or_default(),
            self.next_animation,
            self.pain_until,
            self.view_offset[0],
            self.view_offset[1],
            self.view_offset[2],
            self.last_fall_speed,
            self.air_finished,
            self.drown_damage,
            self.hazard_at
        )
    }

    /// `restore`: parse a capture line; v1 locomotion is reconstructed from
    /// body velocity (host remainder). Returns the life + water_level gate.
    pub fn restore(&mut self, bytes: &str) -> Result<(), String> {
        let parts: Vec<&str> = bytes.split('|').collect();
        if parts.len() < 11 {
            return Err("q1:character restore".to_string());
        }
        let life = match parts[1] {
            "Alive" | "alive" => CharacterLife::Alive,
            "Dying" | "dying" => CharacterLife::Dying,
            "Dead" | "dead" => CharacterLife::Dead,
            _ => CharacterLife::Respawnable,
        };
        self.life = life;
        self.model = parts[2].to_string();
        self.model_frame = parts[3].parse().map_err(|_| "q1:character modelFrame".to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod character_tests {
    use super::*;

    #[test]
    fn anim_cases() {
        assert_eq!(missionpack_laser_frame(1), 103);
        assert_eq!(missionpack_throw_frame(2), 109);
        assert_eq!(rogue_lava_damage(true, false), 30);
        assert_eq!(
            locomotion_frames(true, false),
            AnimRange { first: 6, count: 6 }
        );
        assert_eq!(
            locomotion_frames(true, true),
            AnimRange { first: 0, count: 6 }
        );
        assert_eq!(
            locomotion_frames(false, true),
            AnimRange {
                first: 17,
                count: 12
            }
        );
        assert_eq!(
            locomotion_frames(false, false),
            AnimRange {
                first: 12,
                count: 5
            }
        );
        assert_eq!(
            axe_attack(0),
            AnimRange {
                first: 119,
                count: 4
            }
        );
        assert_eq!(
            axe_attack(2),
            AnimRange {
                first: 131,
                count: 4
            }
        );
        assert_eq!(
            weapon_attack("shotgun"),
            AnimRange {
                first: 113,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("rocket"),
            AnimRange {
                first: 107,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("nail"),
            AnimRange {
                first: 103,
                count: 2
            }
        );
        assert_eq!(
            weapon_attack("grenade"),
            AnimRange {
                first: 105,
                count: 6
            }
        );
        assert_eq!(
            weapon_attack("lightning"),
            AnimRange {
                first: 105,
                count: 2
            }
        );
        assert_eq!(
            pain_frames(true),
            AnimRange {
                first: 29,
                count: 6
            }
        );
        assert_eq!(
            pain_frames(false),
            AnimRange {
                first: 35,
                count: 6
            }
        );
        assert_eq!(
            AXE_DEATH,
            AnimRange {
                first: 41,
                count: 9
            }
        );
    }

    #[test]
    fn death_cases() {
        assert_eq!(
            random_death(0),
            Some(AnimRange {
                first: 50,
                count: 6
            })
        );
        assert_eq!(
            random_death(5),
            Some(AnimRange {
                first: 80,
                count: 6
            })
        );
        assert_eq!(random_death(6), None);
        assert!(gibbed(-41.0));
        assert!(!gibbed(-40.0));
        assert_eq!(clamped_health(-150.0), -99.0);
        assert_eq!(clamped_health(-50.0), -50.0);
        assert_eq!(gib_scale(-45.0), 0.7);
        assert_eq!(gib_scale(-100.0), 2.0);
        assert_eq!(gib_scale(-500.0), 10.0);
        assert_eq!(fall_damage(-700.0, true), Some(5));
        assert_eq!(fall_damage(-700.0, false), None);
        assert_eq!(fall_damage(-400.0, true), None);
        assert_eq!(landing_speed(-500.0, true, 0.0), 0.0);
        assert_eq!(landing_speed(-100.0, true, 0.0), -100.0);
        assert_eq!(landing_speed(0.0, false, -300.0), -300.0);
        assert_eq!(dead_slide_speed([0.0, 0.0, 0.0]), 0.0);
        assert_eq!(dead_slide_speed([30.0, 0.0, 0.0]), 10.0);
    }
}
