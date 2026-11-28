// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 character actor. Port of `src/content/q2/base/player/character.ts`:
//! per-frame math and reset transitions are exact, and the body/combat
//! application (weapon turns, trail/noise gates, death-ownership hooks,
//! ordered die/end-frame body traces) is returned as executing plans the
//! host applies against shared bodies/combat.

/// Gib threshold: health below -40 gibs.
pub const GIB_HEALTH: f64 = -40.0;
/// Respawn delay after death: 1s.
pub const RESPAWN_DELAY: f64 = 1.0;
/// Gib spawn count and models.
pub const GIB_COUNT: i32 = 4;
pub const GIB_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const GIB_HEAD_MODEL: &str = "models/objects/gibs/head2/tris.md2";
pub const GIB_SKULL_MODEL: &str = "models/objects/gibs/skull/tris.md2";
/// Gib velocity clamps.
pub const GIB_CLAMP_XY: f64 = 300.0;
pub const GIB_CLAMP_MIN_Z: f64 = 200.0;
pub const GIB_CLAMP_MAX_Z: f64 = 500.0;
/// Gib lifetime: 10 + 10r.
pub fn gib_lifetime(random: f64) -> f64 {
    10.0 + random * 10.0
}

/// Gib impulse velocity from damage (factor 0.7 below 50, else 1.2).
pub fn gib_velocity(damage: f64, rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    let factor = if damage < 50.0 { 0.7 } else { 1.2 };
    [
        (rx * 2.0 - 1.0) * 100.0 * factor,
        (ry * 2.0 - 1.0) * 100.0 * factor,
        (200.0 + rz * 100.0) * factor,
    ]
}

/// Gib velocity clamp for the thrown meat.
pub fn gib_velocity_clamped(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0].clamp(-300.0, 300.0),
        velocity[1].clamp(-300.0, 300.0),
        velocity[2].clamp(200.0, 500.0),
    ]
}

/// Killer yaw from the attacker's offset (degrees + 360 mod 360).
pub fn killer_yaw(dx: f64, dy: f64) -> f64 {
    (dy.atan2(dx) * 180.0 / std::f64::consts::PI + 360.0) % 360.0
}

/// End-frame eye height: gibbed 8, dead/ducked -2, else 22.
pub fn eye_height(gibbed: bool, dead: bool, ducked: bool) -> f64 {
    if gibbed {
        8.0
    } else if dead || ducked {
        -2.0
    } else {
        22.0
    }
}

/// Body roll from side velocity: sign-preserving, capped at rollAngle.
pub fn body_roll(side: f64, roll_angle: f64, roll_speed: f64) -> f64 {
    let sign = if side < 0.0 { -1.0 } else { 1.0 };
    sign * (side.abs() * roll_angle / roll_speed).min(roll_angle)
}

/// Bob move rate tiers from horizontal speed (grounded only).
pub fn bob_move_rate(speed: f64, grounded: bool) -> f64 {
    if speed < 5.0 || !grounded {
        0.0
    } else if speed > 210.0 {
        0.25
    } else if speed > 100.0 {
        0.125
    } else {
        0.0625
    }
}

/// Animation priority mapping: attack 4, pain 3, reverse 6.
pub fn animation_priority(kind: &str) -> i32 {
    match kind {
        "attack" => 4,
        "pain" => 3,
        _ => 6,
    }
}

/// Respawn button gate: dead past respawn time with the attack button
/// (bit 1; any button in non-deathmatch) or deathmatch flag 1024.
pub fn respawn_ready(deathmatch: bool, deathmatch_flags: i32, latched: i32) -> bool {
    if deathmatch {
        latched & 1 != 0 || deathmatch_flags & 1024 != 0
    } else {
        latched != 0
    }
}

/// Player event to entity-event code (or None for effect events).
pub fn event_code(event: &str) -> Option<i32> {
    match event {
        "q2:footstep" => Some(2),
        "q2:fall-short" => Some(3),
        "q2:fall" => Some(4),
        "q2:fall-far" => Some(5),
        "q2:player-teleport" => Some(6),
        _ => None,
    }
}

/// Respawned animation end frame and view height.
pub const RESPAWN_ANIMATION_END: i32 = 39;
pub const RESPAWN_VIEW_HEIGHT: f64 = 22.0;

/// Death sound: `*deathN.wav` with N in 1..4.
pub fn death_sound_index(random: f64) -> i32 {
    (random * 4.0).floor() as i32 + 1
}

// ---------------------------------------------------------------------------
// Actor (`character.ts` `Q2CharacterActor`).
// ---------------------------------------------------------------------------

use crate::q2_player_rules::{Q2PlayerRules, Q2PlayerState};
use crate::q2_view::{BuildViewInputs, BuildViewState};

/// Character actor on an existing entity. It allocates no actor, body,
/// arsenal, or inventory; body writes, sounds, death ownership and respawn
/// travel stay host seams.
#[derive(Clone, Debug)]
pub struct Q2CharacterActor {
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
    pub pain_index: i32,
    pub death_index: i32,
    pub mode: String,
    pub deathmatch_flags: i32,
    pub environment: bool,
    pub rerelease: bool,
    pub model: String,
    pub skin: i32,
    pub frame: i32,
    pub view_height: f64,
    pub render_flags: i32,
    pub effects: i32,
    option_model: String,
    option_skin: i32,
    /// Rerelease extra `slimeDebounce` (`rerelease/players.ts` extra
    /// state): lava/slime throttle for `q2RereleaseWorldEffects`. Not
    /// part of `CharacterCheckpoint` (rerelease extra is host-owned).
    slime_debounce: f64,
}

impl Q2CharacterActor {
    /// Construction (`airFinished = now + 12`, view height 22).
    pub fn new(
        slot: i32,
        now: f64,
        model: &str,
        skin: i32,
        mode: &str,
        deathmatch_flags: i32,
        environment: bool,
        rerelease: bool,
        rules: Q2PlayerRules,
    ) -> Self {
        let mut state = Q2PlayerState::new(slot, now);
        state.air_finished = now + 12.0;
        Self {
            state,
            rules,
            pain_index: 0,
            death_index: 0,
            mode: mode.to_string(),
            deathmatch_flags,
            environment,
            rerelease,
            model: model.to_string(),
            skin,
            frame: 0,
            view_height: 22.0,
            render_flags: if rerelease { 32768 } else { 0 },
            effects: 0,
            option_model: model.to_string(),
            option_skin: skin,
            slime_debounce: 0.0,
        }
    }

    /// `recordDamage` accumulation. The source stores
    /// `entity.lastAttack` unconditionally first (see
    /// `record_damage_gate`); `feedback` is the parsed Q2 feedback split.
    #[allow(clippy::too_many_arguments)]
    pub fn record_damage(
        &mut self,
        now: f64,
        applied_damage: f64,
        feedback: Option<DamageFeedback>,
        request_knockback: f64,
        point: [f64; 3],
        is_death: bool,
    ) {
        if is_death {
            return;
        }
        let blood = feedback.as_ref().map_or(applied_damage, |f| f.blood);
        let armor = feedback.as_ref().map_or(0.0, |f| f.armor);
        let power_armor = feedback.as_ref().map_or(0.0, |f| f.power_armor);
        let knockback = feedback.as_ref().map_or(request_knockback, |f| f.knockback);
        self.state.damage_blood += blood;
        self.state.damage_armor += armor;
        self.state.damage_power_armor += power_armor;
        self.state.damage_knockback += knockback;
        self.state.damage_from = point;
        if power_armor > 0.0 {
            self.state.power_armor_time = now + 0.2;
        }
    }

    /// `pain` is a source no-op (pain feedback runs in `end_frame`).
    pub fn pain(&self) {}

    /// `afterClientThink` button latching (`latchQ2WeaponButtons`).
    pub fn after_client_think(&mut self, buttons: i32) {
        latch_weapon_buttons(&mut self.state, buttons);
    }

    /// `beginFrame` respawn gate. Returns true when a respawn is requested
    /// (host respawns the actor).
    pub fn begin_frame(&mut self, now: f64) -> bool {
        if self.state.dead
            && now > self.state.respawn_time
            && respawn_ready(
                self.mode == "deathmatch",
                self.deathmatch_flags,
                self.state.latched_buttons,
            )
        {
            self.state.latched_buttons = 0;
            return true;
        }
        if !self.state.dead {
            self.state.latched_buttons = 0;
        }
        false
    }

    /// `respawned` reset transitions (host respawns first, then calls
    /// this, then emits `show_emit` — the source returns `show()`).
    pub fn respawned(&mut self, now: f64) {
        let s = &mut self.state;
        s.dead = false;
        s.gibbed = false;
        s.respawn_time = now;
        s.air_finished = now + 12.0;
        s.drown_damage = 2;
        s.old_water_level = 0;
        s.old_velocity = [0.0, 0.0, 0.0];
        s.damage_alpha = 0.0;
        s.bonus_alpha = 0.0;
        s.fall_time = 0.0;
        s.damage_time = 0.0;
        s.damage_blood = 0.0;
        s.damage_armor = 0.0;
        s.damage_power_armor = 0.0;
        s.damage_knockback = 0.0;
        s.animation_priority = 0;
        s.animation_end = RESPAWN_ANIMATION_END;
        s.event = "q2:player-teleport".to_string();
        self.model = self.option_model.clone();
        self.skin = self.option_skin;
        self.frame = 0;
        self.effects = 0;
        self.render_flags = if self.rerelease { 32768 } else { 0 };
        self.view_height = RESPAWN_VIEW_HEIGHT;
    }

    /// `setAnimation` priority set ("attack" / "pain" / "reverse").
    pub fn set_animation(&mut self, priority: &str, first: i32, last: i32) {
        self.state.animation_priority = animation_priority(priority);
        self.frame = first;
        self.state.animation_end = last;
    }

    /// `die` bookkeeping. `die_application` sequences these results with
    /// the body writes, motion, gib spawns and death-ownership hook into
    /// one executing trace; `randoms` carries the 44 source rolls
    /// in order (4 gibs x 10, head pick, head impulse). `killer` is the
    /// attacker origin when a killer exists.
    #[allow(clippy::too_many_arguments)]
    pub fn die(
        &mut self,
        now: f64,
        health: f64,
        killer: Option<[f64; 3]>,
        victim_origin: [f64; 3],
        fallback_yaw: f64,
        damage: f64,
        ducked: bool,
        body_origin: [f64; 3],
        body_bounds_min: [f64; 3],
        body_bounds_max: [f64; 3],
        body_velocity: [f64; 3],
        randoms: &[f64; 44],
    ) -> DeathBookkeeping {
        let first = !self.state.dead;
        if first {
            self.state.dead = true;
            self.state.respawn_time = now + RESPAWN_DELAY;
        }
        let yaw = match killer {
            None => fallback_yaw,
            Some(killer_origin) => {
                crate::q2_player::killer_yaw(victim_origin, killer_origin, fallback_yaw)
            }
        };
        if first {
            self.state.killer_yaw = yaw;
        }
        if health < GIB_HEALTH && !self.state.gibbed {
            let half = [
                (body_bounds_max[0] - body_bounds_min[0]) * 0.5,
                (body_bounds_max[1] - body_bounds_min[1]) * 0.5,
                (body_bounds_max[2] - body_bounds_min[2]) * 0.5,
            ];
            let center = [
                body_origin[0] + body_bounds_min[0] + half[0],
                body_origin[1] + body_bounds_min[1] + half[1],
                body_origin[2] + body_bounds_min[2] + half[2],
            ];
            let mut gibs = Vec::with_capacity(4);
            for i in 0..4 {
                let r = |k: usize| randoms[i * 10 + k];
                let origin = [
                    center[0] + (r(0) * 2.0 - 1.0) * half[0],
                    center[1] + (r(1) * 2.0 - 1.0) * half[1],
                    center[2] + (r(2) * 2.0 - 1.0) * half[2],
                ];
                let impulse = gib_velocity(damage, r(3), r(4), r(5));
                let velocity = gib_velocity_clamped([
                    body_velocity[0] + impulse[0] * 0.5,
                    body_velocity[1] + impulse[1] * 0.5,
                    body_velocity[2] + impulse[2] * 0.5,
                ]);
                gibs.push(GibSpawn {
                    model: GIB_MEAT_MODEL,
                    origin,
                    velocity,
                    angular_velocity: [r(6) * 600.0, r(7) * 600.0, r(8) * 600.0],
                    expires_at: now + gib_lifetime(r(9)),
                });
            }
            let head = randoms[40] < 0.5;
            let head_model = if head {
                GIB_HEAD_MODEL
            } else {
                GIB_SKULL_MODEL
            };
            let head_skin = if head { 1 } else { 0 };
            let head_impulse = gib_velocity(damage, randoms[41], randoms[42], randoms[43]);
            self.model = head_model.to_string();
            self.skin = head_skin;
            self.frame = 0;
            self.effects = 2;
            self.state.gibbed = true;
            return DeathBookkeeping {
                first,
                killer_yaw: yaw,
                gib_storm: true,
                gibs,
                head_model: Some(head_model),
                head_skin,
                head_impulse: Some(head_impulse),
                death_frames: None,
                death_sound: None,
                death_index: self.death_index,
            };
        }
        if first {
            self.death_index = (self.death_index + 1) % 3;
            let frames = crate::q2_view::q2_death_animation_frames(ducked, self.death_index);
            self.state.animation_priority = 5;
            self.frame = frames.0;
            self.state.animation_end = frames.1;
            let sound = death_sound_index(randoms[0]);
            return DeathBookkeeping {
                first,
                killer_yaw: yaw,
                gib_storm: false,
                gibs: Vec::new(),
                head_model: None,
                head_skin: self.skin,
                head_impulse: None,
                death_frames: Some(frames),
                death_sound: Some(sound),
                death_index: self.death_index,
            };
        }
        DeathBookkeeping {
            first,
            killer_yaw: yaw,
            gib_storm: false,
            gibs: Vec::new(),
            head_model: None,
            head_skin: self.skin,
            head_impulse: None,
            death_frames: None,
            death_sound: None,
            death_index: self.death_index,
        }
    }

    pub fn capture(&self, last_attack: Option<String>) -> CharacterCheckpoint {
        CharacterCheckpoint {
            version: CHARACTER_CHECKPOINT_VERSION,
            pain_index: self.pain_index,
            death_index: self.death_index,
            state: self.state.clone(),
            rules: self.rules.clone(),
            entity: CharacterEntitySnapshot {
                model: self.model.clone(),
                skin: self.skin,
                frame: self.frame,
                view_height: self.view_height,
                render_flags: self.render_flags,
                effects: self.effects,
            },
            last_attack,
        }
    }

    pub fn restore(&mut self, checkpoint: CharacterCheckpoint) {
        self.pain_index = checkpoint.pain_index;
        self.death_index = checkpoint.death_index;
        self.state = checkpoint.state;
        self.rules = checkpoint.rules;
        self.model = checkpoint.entity.model;
        self.skin = checkpoint.entity.skin;
        self.frame = checkpoint.entity.frame;
        self.view_height = checkpoint.entity.view_height;
        self.render_flags = checkpoint.entity.render_flags;
        self.effects = checkpoint.entity.effects;
    }
}

/// Q2 damage feedback split (`DamageDecision.feedback` when `kind == "q2"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageFeedback {
    pub blood: f64,
    pub armor: f64,
    pub power_armor: f64,
    pub knockback: f64,
}

/// One gib entity spawn (`spawnGib`; expiry is absolute time).
#[derive(Clone, Debug, PartialEq)]
pub struct GibSpawn {
    pub model: &'static str,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub expires_at: f64,
}

/// `die` bookkeeping result.
#[derive(Clone, Debug, PartialEq)]
pub struct DeathBookkeeping {
    pub first: bool,
    pub killer_yaw: f64,
    pub gib_storm: bool,
    pub gibs: Vec<GibSpawn>,
    pub head_model: Option<&'static str>,
    pub head_skin: i32,
    pub head_impulse: Option<[f64; 3]>,
    pub death_frames: Option<(i32, i32)>,
    pub death_sound: Option<i32>,
    pub death_index: i32,
}

// ---------------------------------------------------------------------------
// Body/combat application legs (`character.ts` `die` body writes,
// `throwClientHead`, `bodyDie`, `respawned` body reset, `recordDamage`
// combat accumulation). `die()` only books the state; these pure plans
// turn that bookkeeping into the host body/combat writes so a live host
// can execute them without re-deriving the source math.
// ---------------------------------------------------------------------------

/// Death body pose (`die` first step): level angles, flattened bounds,
/// toss motion. `z` flatten is on the max corner only (source writes
/// `bounds.max.z = -8`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DieBodyPose {
    pub angles: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub motion: &'static str,
    pub solid: &'static str,
    pub can_take_damage: bool,
}

/// `die` body pose: yaw preserved, pitch/roll zeroed, max Z flattened
/// to -8, motion toss, solid box. Always applied, even on repeat deaths.
pub fn die_body_pose(
    body_angles: [f64; 3],
    body_bounds_min: [f64; 3],
    body_bounds_max: [f64; 3],
) -> DieBodyPose {
    DieBodyPose {
        angles: [0.0, body_angles[1], 0.0],
        bounds_min: body_bounds_min,
        bounds_max: [body_bounds_max[0], body_bounds_max[1], -8.0],
        motion: "toss",
        solid: "box",
        can_take_damage: true,
    }
}

/// Thrown client head body (`throwClientHead` / gib head leg): origin
/// lifted 32, head bounds, bounce motion, no solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GibHeadBody {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub motion: &'static str,
    pub can_take_damage: bool,
}

/// Head leg from the gib storm bookkeeping: the impulse is the full
/// `gib_velocity` draw (source adds it to the body velocity without the
/// 0.5 gib scaling).
pub fn gib_head_body(
    body_origin: [f64; 3],
    body_velocity: [f64; 3],
    head_impulse: [f64; 3],
) -> GibHeadBody {
    GibHeadBody {
        origin: [body_origin[0], body_origin[1], body_origin[2] + 32.0],
        velocity: [
            body_velocity[0] + head_impulse[0],
            body_velocity[1] + head_impulse[1],
            body_velocity[2] + head_impulse[2],
        ],
        bounds_min: [-16.0, -16.0, 0.0],
        bounds_max: [16.0, 16.0, 16.0],
        solid: "none",
        motion: "bounce",
        can_take_damage: false,
    }
}

/// `bodyDie` fallback body (`bodyDie` when health < -40): drop 48, head
/// throw, gib sound. Kept separate so the host can route foreign actors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyDiePlan {
    pub drop_z: f64,
    pub gib_sound: &'static str,
    pub gib_count: i32,
    pub gib_model: &'static str,
}

/// `bodyDie` plan: only when health is below the gib threshold.
pub fn body_die_plan(health: f64) -> Option<BodyDiePlan> {
    if health < GIB_HEALTH {
        Some(BodyDiePlan {
            drop_z: -48.0,
            gib_sound: GIB_SOUND,
            gib_count: GIB_COUNT,
            gib_model: GIB_MEAT_MODEL,
        })
    } else {
        None
    }
}

/// Combat traits (`setTraits` legs) after a death/gib.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatTraits {
    pub can_take_damage: bool,
    pub invulnerable: bool,
}

/// Traits after `die`: gibbed -> no damage; otherwise damage allowed.
pub fn combat_traits_after_die(gibbed: bool, god: bool) -> CombatTraits {
    CombatTraits {
        can_take_damage: !gibbed,
        invulnerable: god || gibbed,
    }
}

/// Traits after `putInServer`: spectators take no damage; otherwise
/// damage follows god.
pub fn combat_traits_after_put_in_server(spectator: bool, god: bool) -> CombatTraits {
    CombatTraits {
        can_take_damage: !spectator,
        invulnerable: god,
    }
}

/// Respawn entity mirror (`respawned`): option model/skin restored,
/// frame 0, effects 0, rerelease render flag, view height 22.
#[derive(Clone, Debug, PartialEq)]
pub struct RespawnBodyReset {
    pub model: String,
    pub skin: i32,
    pub frame: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub view_height: f64,
}

/// `respawned` body reset over the actor's option model/skin.
pub fn respawn_body_reset(
    option_model: &str,
    option_skin: i32,
    rerelease: bool,
) -> RespawnBodyReset {
    RespawnBodyReset {
        model: option_model.to_string(),
        skin: option_skin,
        frame: 0,
        effects: 0,
        render_flags: if rerelease { 32768 } else { 0 },
        view_height: RESPAWN_VIEW_HEIGHT,
    }
}

/// `recordDamage` combat accumulation (`damageBlood` etc. + power-armor
/// timestamp). Mirrors `Q2CharacterActor::record_damage` as a free leg so
/// the player director can execute the same math over `Q2PlayerState`.
#[allow(clippy::too_many_arguments)]
pub fn apply_record_damage(
    state: &mut crate::q2_player_rules::Q2PlayerState,
    now: f64,
    applied_damage: f64,
    feedback: Option<DamageFeedback>,
    request_knockback: f64,
    point: [f64; 3],
    is_death: bool,
) {
    if is_death {
        return;
    }
    let blood = feedback.as_ref().map_or(applied_damage, |f| f.blood);
    let armor = feedback.as_ref().map_or(0.0, |f| f.armor);
    let power_armor = feedback.as_ref().map_or(0.0, |f| f.power_armor);
    let knockback = feedback.as_ref().map_or(request_knockback, |f| f.knockback);
    state.damage_blood += blood;
    state.damage_armor += armor;
    state.damage_power_armor += power_armor;
    state.damage_knockback += knockback;
    state.damage_from = point;
    if power_armor > 0.0 {
        state.power_armor_time = now + 0.2;
    }
}

impl Q2CharacterActor {
    /// `die` body pose application (host executes the pose write).
    pub fn die_body_pose(
        &self,
        body_angles: [f64; 3],
        body_bounds_min: [f64; 3],
        body_bounds_max: [f64; 3],
    ) -> DieBodyPose {
        die_body_pose(body_angles, body_bounds_min, body_bounds_max)
    }

    /// Gib head leg from a `die` bookkeeping result (None when not gibbed).
    pub fn gib_head_body_from(
        &self,
        bookkeeping: &DeathBookkeeping,
        body_origin: [f64; 3],
        body_velocity: [f64; 3],
    ) -> Option<GibHeadBody> {
        match (bookkeeping.head_model, bookkeeping.head_impulse) {
            (Some(_), Some(impulse)) => Some(gib_head_body(body_origin, body_velocity, impulse)),
            _ => None,
        }
    }

    /// Combat traits for the current gib/god state.
    pub fn combat_traits(&self) -> CombatTraits {
        combat_traits_after_die(self.state.gibbed, self.state.god)
    }

    /// `respawned` body reset over this actor's option model/skin.
    pub fn respawn_body_reset(&self) -> RespawnBodyReset {
        respawn_body_reset(&self.option_model, self.option_skin, self.rerelease)
    }
}

/// Checkpoint version.
pub const CHARACTER_CHECKPOINT_VERSION: u32 = 1;

/// Entity mirror carried by the actor (`Q2CharacterCheckpoint.entity` subset;
/// body-scoped fields such as attached models, old frame and flags stay
/// host-owned).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterEntitySnapshot {
    pub model: String,
    pub skin: i32,
    pub frame: i32,
    pub view_height: f64,
    pub render_flags: i32,
    pub effects: i32,
}

/// `Q2CharacterCheckpoint` (the last-attack value is an opaque host reference).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterCheckpoint {
    pub version: u32,
    pub pain_index: i32,
    pub death_index: i32,
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
    pub entity: CharacterEntitySnapshot,
    pub last_attack: Option<String>,
}

// ---------------------------------------------------------------------------
// Frame application legs (`foundation/weapons/turn.ts` over the actor
// state, `index.ts` `beginFrame` trail, `character.ts` context noise
// gate). The director owns intermission/spectator routing around these
// legs; the math, gates and ordering are the source's.
// ---------------------------------------------------------------------------

/// `latchQ2WeaponButtons` over `Q2PlayerState` (also `afterClientThink`).
pub fn latch_weapon_buttons(state: &mut Q2PlayerState, buttons: i32) {
    state.latched_buttons |= buttons & !state.buttons;
    state.buttons = buttons;
}

/// One weapon think invocation (`weapons.tick` with `latchedAttack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponTick {
    pub latched_attack: bool,
}

/// `earlyQ2WeaponTurn`: when attack is latched and the weapon has not
/// thunk this frame, mark thunk and tick with `latchedAttack = true`.
pub fn early_weapon_turn(state: &mut Q2PlayerState) -> Option<WeaponTick> {
    if state.latched_buttons & 1 != 0 && !state.weapon_thunk {
        state.weapon_thunk = true;
        return Some(WeaponTick {
            latched_attack: true,
        });
    }
    None
}

/// `beginQ2WeaponTurn`: tick when allowed and not yet thunk (exactly
/// once per frame across the early/begin pair); every other path clears
/// the thunk (source `else` arm), including allowed-but-already-thunk.
pub fn begin_weapon_turn(state: &mut Q2PlayerState, allowed: bool) -> Option<WeaponTick> {
    if allowed && !state.weapon_thunk {
        Some(WeaponTick {
            latched_attack: state.latched_buttons & 1 != 0,
        })
    } else {
        state.weapon_thunk = false;
        None
    }
}

/// Player trail emission (`Q2PlayerEvent` kind `trail` payload).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailEmit {
    pub origin: [f64; 3],
    pub time: f64,
}

/// `Q2Players::beginFrame` trail leg: alive players outside deathmatch
/// emit a trail at the body origin (before the latch clear). Intermission
/// and dead frames return earlier in the source and emit nothing.
pub fn trail_emit(
    mode: &str,
    intermission: bool,
    dead: bool,
    body_origin: [f64; 3],
    now: f64,
) -> Option<TrailEmit> {
    if intermission || dead || mode == "deathmatch" {
        return None;
    }
    Some(TrailEmit {
        origin: body_origin,
        time: now,
    })
}

/// Entity flag that suppresses player noise (`flags & 0x8000`).
pub const NOISE_SUPPRESS_FLAG: i32 = 0x8000;

/// Context noise gate (`character.ts` `context().hooks.noise`): PlayerNoise
/// ignores self noises during a landmark free fall, for 0.1s after it
/// (`landmarkNoiseTime >= now`), and while flag `0x8000` is set.
pub fn noise_suppressed(
    landmark_free_fall: bool,
    landmark_noise_time: f64,
    now: f64,
    entity_flags: i32,
) -> bool {
    landmark_free_fall || landmark_noise_time >= now || entity_flags & NOISE_SUPPRESS_FLAG != 0
}

/// Player noise emission (`hooks.noise(actor, body.origin)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseEmit {
    pub origin: [f64; 3],
}

// ---------------------------------------------------------------------------
// Death-ownership legs (`character.ts` `die` killer resolution and the
// `host.died` hook the selected campaign/inventory owns: obituary print,
// scoring, death drops and respawn travel — `index.ts` `obituary` /
// `applyScore`). Drops and travel stay with that owner; the obituary
// text and score routing execute here.
// ---------------------------------------------------------------------------

/// `die` killer pick: a non-self attacker wins; otherwise a non-self
/// inflictor; otherwise no killer (yaw falls back to the body yaw).
pub fn resolve_killer_actor(
    attacker: Option<i64>,
    inflictor: Option<i64>,
    victim: i64,
) -> Option<i64> {
    match attacker {
        Some(actor) if actor != victim => Some(actor),
        _ => match inflictor {
            Some(actor) if actor != victim => Some(actor),
            _ => None,
        },
    }
}

/// `recordDamage` gate: the last attack is stored unconditionally
/// (even for the death reaction); damage accumulation runs only for
/// non-death reactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordDamageGate {
    pub store_attack: bool,
    pub accumulate: bool,
}

/// `recordDamage` entry gate over the reaction kind.
pub fn record_damage_gate(is_death: bool) -> RecordDamageGate {
    RecordDamageGate {
        store_attack: true,
        accumulate: !is_death,
    }
}

/// Obituary attacker identity (`states.get(reaction.attacker)` plus the
/// live-actor facts `obituary`/`applyScore` read).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryAttacker {
    pub actor: i64,
    pub slot: u32,
    pub name: String,
    pub gender: String,
    /// Attacker is a tracked player (`states.has(attacker)`).
    pub is_player: bool,
}

/// Score callback recipient (`q2Obituary` `score(recipient, change)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreRecipient {
    Victim,
    Attacker,
}

/// One score application. Without a score hook the host adds `change`
/// directly (`apply_score_direct`); with one, `scorer` is the resolved
/// recipient entity — `None` mirrors the source throw when the attacker
/// recipient has no live actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoreApplication {
    pub recipient: ScoreRecipient,
    pub change: i32,
    pub means: i32,
    pub via_hook: bool,
    pub scorer: Option<ScoreRecipient>,
}

/// `obituary` execution: broadcast print text, the victim's `enemy`
/// pick, and the ordered score applications `q2Obituary` performs.
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryHookPlan {
    pub print_text: String,
    pub print_level: &'static str,
    pub enemy: Option<i64>,
    pub scores: Vec<ScoreApplication>,
}

/// `obituary` + `applyScore` over resolved identities. `means_q2` is the
/// last attack's means of death when its cause kind is `q2` (else the
/// source uses 0); `attacker_live` is `game.entity(attacker) !== null`.
#[allow(clippy::too_many_arguments)]
pub fn obituary_hook_plan(
    victim_actor: i64,
    victim: crate::q2_obituary::Q2ObituaryPlayer<'_>,
    attacker: Option<&ObituaryAttacker>,
    means_q2: Option<i32>,
    mode: &str,
    score_hook: bool,
    attacker_live: bool,
) -> ObituaryHookPlan {
    let means = means_q2.unwrap_or(0);
    let attacker_player = attacker.map(|a| crate::q2_obituary::Q2ObituaryPlayer {
        name: &a.name,
        gender: &a.gender,
        slot: a.slot,
    });
    let (print_text, deltas) = crate::q2_obituary::q2_obituary(
        victim,
        attacker_player,
        means,
        mode == "deathmatch",
        mode == "coop",
    );
    let enemy = attacker
        .filter(|a| a.actor != victim_actor && a.is_player)
        .map(|a| a.actor);
    let mut scores = Vec::new();
    if deltas.victim_score != 0 {
        scores.push(ScoreApplication {
            recipient: ScoreRecipient::Victim,
            change: deltas.victim_score,
            means,
            via_hook: score_hook,
            scorer: if score_hook {
                Some(ScoreRecipient::Victim)
            } else {
                None
            },
        });
    }
    if deltas.attacker_score != 0 {
        scores.push(ScoreApplication {
            recipient: ScoreRecipient::Attacker,
            change: deltas.attacker_score,
            means,
            via_hook: score_hook,
            scorer: if score_hook && attacker_live {
                Some(ScoreRecipient::Attacker)
            } else {
                None
            },
        });
    }
    ObituaryHookPlan {
        print_text,
        print_level: "medium",
        enemy,
        scores,
    }
}

/// Default score application (`recipient.score += change`) used when no
/// score hook is installed.
pub fn apply_score_direct(state: &mut Q2PlayerState, change: i32) {
    state.score += change;
}

// ---------------------------------------------------------------------------
// Emit descriptors (`character.ts` private `sound` / `show`, the
// `endFrame` effect fallback, and `q2ClientEffects` loop transitions).
// ---------------------------------------------------------------------------

/// Gib sound path (`misc/udeath.wav`, channel 4).
pub const GIB_SOUND: &str = "misc/udeath.wav";

/// Death sound path: `*deathN.wav` with N in 1..4 (channel 2).
pub fn death_sound_path(random: f64) -> String {
    format!("*death{}.wav", death_sound_index(random))
}

/// Sound presentation emission (`Q2PresentationEvent` kind `sound`).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundEmit {
    pub path: String,
    pub channel: i32,
    pub origin: [f64; 3],
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
    /// `"once"` / `"start"` / `"stop"`.
    pub loop_kind: &'static str,
}

/// One-shot sound at the body origin (`sound(path, channel)` defaults:
/// volume 1, attenuation 1, unreliable, loop once).
pub fn sound_emit(path: &str, channel: i32, origin: [f64; 3]) -> SoundEmit {
    SoundEmit {
        path: path.to_string(),
        channel,
        origin,
        volume: 1.0,
        attenuation: 1.0,
        reliable: false,
        loop_kind: "once",
    }
}

/// Loop transition emissions (channel 0): stop the old loop, then start
/// the new one, in source order.
pub fn loop_sound_emits(
    stop: &Option<String>,
    start: &Option<String>,
    origin: [f64; 3],
) -> Vec<SoundEmit> {
    let mut emits = Vec::new();
    if let Some(path) = stop {
        emits.push(SoundEmit {
            loop_kind: "stop",
            ..sound_emit(path, 0, origin)
        });
    }
    if let Some(path) = start {
        emits.push(SoundEmit {
            loop_kind: "start",
            ..sound_emit(path, 0, origin)
        });
    }
    emits
}

/// Model presentation emission (`show()`; kind `model`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelEmit {
    pub model: String,
    pub attached_models: [String; 3],
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
}

/// Effect presentation emission (the `endFrame` fallback for state events
/// without an entity-event code: zero direction, count 1, color 0).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectEmit {
    pub effect: String,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub count: i32,
    pub color: i32,
}

/// Effect emit for a pending state event at the body origin.
pub fn effect_emit(event: &str, body_origin: [f64; 3]) -> EffectEmit {
    EffectEmit {
        effect: event.to_string(),
        origin: body_origin,
        direction: [0.0, 0.0, 0.0],
        count: 1,
        color: 0,
    }
}

// ---------------------------------------------------------------------------
// Die application trace (`character.ts` `die` as one ordered plan: body
// pose write, motion, death-ownership hook, gib storm / death sound,
// combat traits, link, show).
// ---------------------------------------------------------------------------

/// Partial combat-trait write (`combat.setTraits` patch semantics:
/// `None` leaves the trait untouched).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatTraitsPatch {
    pub can_take_damage: Option<bool>,
    pub invulnerable: Option<bool>,
}

/// Gib trait patch: `setTraits({ canTakeDamage: false })`.
pub const GIB_TRAITS_PATCH: CombatTraitsPatch = CombatTraitsPatch {
    can_take_damage: Some(false),
    invulnerable: None,
};

/// One ordered step of the `die` body/combat application.
#[derive(Clone, Debug, PartialEq)]
pub enum DieStep {
    /// Write the death pose into the shared body.
    WritePose(DieBodyPose),
    /// `host.motion(actor, kind, solid)`.
    Motion {
        kind: &'static str,
        solid: &'static str,
    },
    /// First-death ownership hook (`host.died`): the campaign/inventory
    /// owner runs the obituary/score plan, drops and respawn travel.
    DiedHook,
    /// Sound emission at the body origin.
    Sound(SoundEmit),
    /// `host.spawnGib(gib)`.
    SpawnGib(GibSpawn),
    /// Write the thrown-head body.
    WriteHead(GibHeadBody),
    /// `combat.setTraits` patch.
    SetTraits(CombatTraitsPatch),
    /// `bodies.link(actor)`.
    Link,
    /// `show()` model emission.
    Show(ModelEmit),
}

/// `die` bookkeeping plus its ordered body/combat application trace.
#[derive(Clone, Debug, PartialEq)]
pub struct DieApplicationPlan {
    pub bookkeeping: DeathBookkeeping,
    pub steps: Vec<DieStep>,
}

/// Assemble the `die` trace from bookkeeping in source order. The pose
/// write and toss motion always run (even on repeat deaths); the gib
/// storm runs whenever the bookkeeping gibbed (also on repeat deaths);
/// the ownership hook and death sound are first-death only; link and
/// show close every path.
pub fn die_application_plan(
    bookkeeping: &DeathBookkeeping,
    pose: DieBodyPose,
    body_origin: [f64; 3],
    body_velocity: [f64; 3],
    show: ModelEmit,
) -> DieApplicationPlan {
    let mut steps = vec![
        DieStep::WritePose(pose),
        DieStep::Motion {
            kind: "toss",
            solid: "box",
        },
    ];
    if bookkeeping.first {
        steps.push(DieStep::DiedHook);
    }
    if bookkeeping.gib_storm {
        steps.push(DieStep::Sound(sound_emit(GIB_SOUND, 4, body_origin)));
        for gib in &bookkeeping.gibs {
            steps.push(DieStep::SpawnGib(gib.clone()));
        }
        if let Some(impulse) = bookkeeping.head_impulse {
            steps.push(DieStep::WriteHead(gib_head_body(
                body_origin,
                body_velocity,
                impulse,
            )));
        }
        steps.push(DieStep::Motion {
            kind: "bounce",
            solid: "none",
        });
        steps.push(DieStep::SetTraits(GIB_TRAITS_PATCH));
    } else if let Some(index) = bookkeeping.death_sound {
        steps.push(DieStep::Sound(sound_emit(
            &format!("*death{index}.wav"),
            2,
            body_origin,
        )));
    }
    steps.push(DieStep::Link);
    steps.push(DieStep::Show(show));
    DieApplicationPlan {
        bookkeeping: bookkeeping.clone(),
        steps,
    }
}

impl Q2CharacterActor {
    /// Early weapon turn (`afterClientThink` non-spectator leg): the
    /// director skips it during intermission; spectators chase instead.
    pub fn early_weapon_tick(&mut self) -> Option<WeaponTick> {
        if self.state.spectator || !self.state.use_q2_weapons {
            return None;
        }
        early_weapon_turn(&mut self.state)
    }

    /// Begin-frame weapon turn: allowed when Q2 weapons are in use and
    /// the actor is not spectating; runs before the dead-frame routing.
    pub fn begin_weapon_tick(&mut self) -> Option<WeaponTick> {
        let allowed = self.state.use_q2_weapons && !self.state.spectator;
        begin_weapon_turn(&mut self.state, allowed)
    }

    /// Begin-frame trail leg over this actor's mode/death state.
    pub fn trail_emit(
        &self,
        intermission: bool,
        body_origin: [f64; 3],
        now: f64,
    ) -> Option<TrailEmit> {
        trail_emit(&self.mode, intermission, self.state.dead, body_origin, now)
    }

    /// Noise emission through the context gate (None when suppressed).
    pub fn noise_emit(
        &self,
        entity_flags: i32,
        body_origin: [f64; 3],
        now: f64,
    ) -> Option<NoiseEmit> {
        if noise_suppressed(
            self.state.landmark_free_fall,
            self.state.landmark_noise_time,
            now,
            entity_flags,
        ) {
            None
        } else {
            Some(NoiseEmit {
                origin: body_origin,
            })
        }
    }

    /// Death-ownership hook plan (`host.died` content: obituary print +
    /// score routing). First deaths only — the source calls `died`
    /// inside the `first` block, before the gib/death-sound legs.
    #[allow(clippy::too_many_arguments)]
    pub fn died_hook_plan(
        &self,
        first: bool,
        victim_actor: i64,
        attacker: Option<&ObituaryAttacker>,
        means_q2: Option<i32>,
        score_hook: bool,
        attacker_live: bool,
    ) -> Option<ObituaryHookPlan> {
        if !first {
            return None;
        }
        Some(obituary_hook_plan(
            victim_actor,
            crate::q2_obituary::Q2ObituaryPlayer {
                name: &self.state.name,
                gender: &self.state.gender,
                slot: self.state.slot as u32,
            },
            attacker,
            means_q2,
            &self.mode,
            score_hook,
            attacker_live,
        ))
    }

    /// One-shot sound emit at the body origin (`sound(path, channel)`).
    pub fn sound_emit(&self, path: &str, channel: i32, body_origin: [f64; 3]) -> SoundEmit {
        sound_emit(path, channel, body_origin)
    }

    /// `show()` model emit over the actor's mirrored entity fields.
    pub fn show_emit(
        &self,
        attached_models: [String; 3],
        old_frame: i32,
        scale: f64,
        alpha: f64,
    ) -> ModelEmit {
        ModelEmit {
            model: self.model.clone(),
            attached_models,
            frame: self.frame,
            old_frame,
            scale,
            alpha,
            skin: self.skin,
            effects: self.effects,
            render_flags: self.render_flags,
        }
    }

    /// `show()` with `Q2Entity` defaults (no attached models, old frame
    /// -1, scale/alpha 1) for hosts that track no attached models.
    pub fn show_emit_default(&self) -> ModelEmit {
        self.show_emit([String::new(), String::new(), String::new()], -1, 1.0, 1.0)
    }

    /// Full `die`: bookkeeping plus the ordered application trace. The
    /// pose and gib math read the same pre-death body snapshot; the show
    /// emit reads the final (possibly head-swapped) entity mirror.
    #[allow(clippy::too_many_arguments)]
    pub fn die_application(
        &mut self,
        now: f64,
        health: f64,
        killer: Option<[f64; 3]>,
        victim_origin: [f64; 3],
        fallback_yaw: f64,
        damage: f64,
        ducked: bool,
        body_origin: [f64; 3],
        body_angles: [f64; 3],
        body_bounds_min: [f64; 3],
        body_bounds_max: [f64; 3],
        body_velocity: [f64; 3],
        randoms: &[f64; 44],
        attached_models: [String; 3],
        old_frame: i32,
        scale: f64,
        alpha: f64,
    ) -> DieApplicationPlan {
        let pose = die_body_pose(body_angles, body_bounds_min, body_bounds_max);
        let bookkeeping = self.die(
            now,
            health,
            killer,
            victim_origin,
            fallback_yaw,
            damage,
            ducked,
            body_origin,
            body_bounds_min,
            body_bounds_max,
            body_velocity,
            randoms,
        );
        let show = self.show_emit(attached_models, old_frame, scale, alpha);
        die_application_plan(&bookkeeping, pose, body_origin, body_velocity, show)
    }
}

// ---------------------------------------------------------------------------
// End-frame orchestration (`character.ts` `endFrame`).
// ---------------------------------------------------------------------------

/// End-frame inputs (host-supplied movement/power/weapon snapshot).
pub struct CharacterEndFrameInputs {
    pub intermission: bool,
    pub now: f64,
    pub health: f64,
    pub view_angles: [f64; 3],
    pub body_velocity: [f64; 3],
    pub body_origin: [f64; 3],
    pub ducked: bool,
    pub grounded: bool,
    pub animate_q2: bool,
    pub water_level: i32,
    pub water_type: i32,
    pub contents: i32,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub invulnerability_until: f64,
    pub quad_until: f64,
    pub invis_until: f64,
    pub power_armor_kind: u8,
    pub armor_regular_points: i64,
    pub armor_powered_cells: i64,
    pub armor_has_powered: bool,
    pub ammo_count: i64,
    pub recoil: [f64; 3],
    pub kick_angles: [f64; 3],
    pub weapon_name: Option<&'static str>,
    pub weapon_loop: String,
    pub rules: crate::q2_view::ViewRules,
    pub in_deathmatch_noflag: bool,
    pub deathmatch: bool,
    /// Entity flags for the context noise gate (`flags & 0x8000`).
    pub entity_flags: i32,
}

/// End-frame emissions (view + sounds + damage + entity events).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterEndFrameOutcome {
    pub view: crate::q2_view::BuildViewOutput,
    pub body_angles: [f64; 3],
    pub entity_event: Option<i32>,
    /// Effect event name when the state event is not an entity-event code.
    pub effect_event: Option<String>,
    pub sounds: Vec<(&'static str, u8)>,
    pub damages: Vec<(i32, i32, i32)>,
    pub wet_flag: Option<bool>,
    pub pain_sound_severity: Option<i32>,
    pub loop_stop: Option<String>,
    pub loop_start: Option<String>,
    pub view_height: f64,
    /// Player noises that passed the context noise gate, in order.
    pub noises: Vec<NoiseEmit>,
    /// Full effect emission for `effect_event` (body origin, zero
    /// direction, count 1, color 0).
    pub effect_emit: Option<EffectEmit>,
    /// Loop stop/start sound emissions (channel 0), in order.
    pub loop_emits: Vec<SoundEmit>,
    /// Closing `show()` model emission (absent on intermission, whose
    /// source path returns after the view emit only).
    pub show: Option<ModelEmit>,
}

fn right_vector(view_angles: [f64; 3]) -> [f64; 3] {
    let vectors = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: view_angles[0] as f32,
            y: view_angles[1] as f32,
            z: view_angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Native,
    );
    [
        vectors.right.x as f64,
        vectors.right.y as f64,
        vectors.right.z as f64,
    ]
}

/// Static bag equivalent of a `q2RereleaseWorldEffects` sound path. The
/// kernel emits only fixed paths (plus the `wade1`..`wade3` cycle); the
/// owned path is always carried by the `Sound` step — this lookup only
/// feeds the `&'static str` outcome bag.
fn rerelease_bag_sound(path: &str) -> Option<&'static str> {
    match path {
        "*drown1.wav" => Some("*drown1.wav"),
        "*gurp1.wav" => Some("*gurp1.wav"),
        "*gurp2.wav" => Some("*gurp2.wav"),
        "player/burn1.wav" => Some("player/burn1.wav"),
        "player/burn2.wav" => Some("player/burn2.wav"),
        "player/gasp1.wav" => Some("player/gasp1.wav"),
        "player/gasp2.wav" => Some("player/gasp2.wav"),
        "player/lava_in.wav" => Some("player/lava_in.wav"),
        "player/u_breath1.wav" => Some("player/u_breath1.wav"),
        "player/u_breath2.wav" => Some("player/u_breath2.wav"),
        "player/wade1.wav" => Some("player/wade1.wav"),
        "player/wade2.wav" => Some("player/wade2.wav"),
        "player/wade3.wav" => Some("player/wade3.wav"),
        "player/watr_in.wav" => Some("player/watr_in.wav"),
        "player/watr_out.wav" => Some("player/watr_out.wav"),
        "player/watr_un.wav" => Some("player/watr_un.wav"),
        _ => None,
    }
}

impl Q2CharacterActor {
    /// `endFrame`: view height, world effects, body roll, bob, falling
    /// damage, damage feedback, build view, footstep event, client effects
    /// and client animation — in source order. Thin wrapper over
    /// `end_frame_application` with the deterministic random picks
    /// (`EndFrameRandoms::default()`); only the bag outcome is returned.
    pub fn end_frame(&mut self, inputs: &CharacterEndFrameInputs) -> CharacterEndFrameOutcome {
        self.end_frame_application(inputs, EndFrameRandoms::default())
            .outcome
    }

    /// Full `endFrame`: the `end_frame` outcome plus the ordered
    /// application trace (world-effect sounds/damages/noises, body-angles
    /// write, falling damage, pain sound, powerup warning beep, view
    /// emit, entity-event/effect emit, loop sounds, show) in source emit
    /// order. Edition branches by `self.rerelease` (`rerelease/players.ts`
    /// overrides): world effects run the rerelease variant, and the
    /// falling-damage leg is a no-op (rerelease falling damage runs from
    /// `afterClientThink` off `impactDelta`, not from `endFrame`).
    /// order. `randoms` carries the frame's `host.random()` draws (world
    /// gurp/burn coins, pain-sound variant). On intermission the trace is
    /// the power beep (when due) and the view emit only — the source
    /// returns after `host.view` with no body write or show.
    pub fn end_frame_application(
        &mut self,
        inputs: &CharacterEndFrameInputs,
        randoms: EndFrameRandoms,
    ) -> EndFrameApplicationPlan {
        use crate::q2_environment::{
            q2_falling_damage, q2_world_effects_coined, EnvEvent, FallingInputs,
            WorldEffectsInputs, WorldEffectsState,
        };
        use crate::q2_rerelease_environment::{
            q2_rerelease_world_effects, RereleaseEffectsInputs, RereleaseEffectsState,
            RereleaseEnvEvent,
        };
        use crate::q2_view::{
            q2_build_view, q2_client_loop, q2_damage_feedback, q2_effects, q2_loop_sound,
            DamageFeedbackState, Q2AnimState, Q2EffectsInput,
        };
        let now = inputs.now;
        if inputs.intermission {
            let mut build_state = self.build_view_state();
            let build_inputs = self.build_view_inputs(inputs, 0);
            let view = q2_build_view(&mut build_state, &build_inputs, inputs.rules);
            self.apply_build_view(&build_state, &view);
            // The power beep fires inside `q2BuildView` even on
            // intermission, before `host.view` receives the view.
            let mut steps = Vec::new();
            if let Some(path) = view.power_sound {
                steps.push(EndFrameStep::Sound(sound_emit(
                    path,
                    crate::q2_view::POWER_SOUND_CHANNEL,
                    inputs.body_origin,
                )));
            }
            steps.push(EndFrameStep::View(view.clone()));
            return EndFrameApplicationPlan {
                outcome: CharacterEndFrameOutcome {
                    view,
                    body_angles: [0.0, 0.0, 0.0],
                    entity_event: None,
                    effect_event: None,
                    sounds: Vec::new(),
                    damages: Vec::new(),
                    wet_flag: None,
                    pain_sound_severity: None,
                    loop_stop: None,
                    loop_start: None,
                    view_height: self.view_height,
                    noises: Vec::new(),
                    effect_emit: None,
                    loop_emits: Vec::new(),
                    show: None,
                },
                steps,
            };
        }
        self.view_height = eye_height(self.state.gibbed, self.state.dead, inputs.ducked);
        let mut sounds: Vec<(&'static str, u8)> = Vec::new();
        let mut damages: Vec<(i32, i32, i32)> = Vec::new();
        let mut noises: Vec<NoiseEmit> = Vec::new();
        let mut wet_flag: Option<bool> = None;
        let mut steps: Vec<EndFrameStep> = Vec::new();
        if self.environment && self.rerelease {
            // `rerelease/players.ts` overrides `worldEffects` with
            // `q2RereleaseWorldEffects`: slime-debounced lava/slime, the
            // wade warning, `*drown1.wav`, health-gated surfacing gasps.
            // Same event kinds as the base leg, same steps.
            let mut wf_state = RereleaseEffectsState {
                old_water_level: self.state.old_water_level,
                air_finished: self.state.air_finished,
                next_drown_time: self.state.next_drown_time,
                drown_damage: self.state.drown_damage,
                pain_debounce: self.state.pain_debounce,
                breather_sound: self.state.breather_sound,
                slime_debounce: self.slime_debounce,
                wet: false,
            };
            let events = q2_rerelease_world_effects(
                &mut wf_state,
                &RereleaseEffectsInputs {
                    water_level: inputs.water_level,
                    water_type: inputs.water_type,
                    now,
                    health: inputs.health,
                    breather_until: inputs.breather_until,
                    enviro_until: inputs.enviro_until,
                    invulnerability_until: inputs.invulnerability_until,
                    noclip: self.state.noclip,
                    spectator: self.state.spectator,
                    gurp_coin: randoms.gurp < 0.5,
                    burn_coin: randoms.burn < 0.5,
                },
            );
            for env_event in &events {
                match env_event {
                    RereleaseEnvEvent::Sound { path, channel } => {
                        if let Some(bag) = rerelease_bag_sound(path) {
                            sounds.push((bag, *channel as u8));
                        }
                        steps.push(EndFrameStep::Sound(sound_emit(
                            path,
                            *channel,
                            inputs.body_origin,
                        )));
                    }
                    RereleaseEnvEvent::Damage {
                        amount,
                        means,
                        flags,
                    } => {
                        damages.push((*amount, *means, *flags));
                        steps.push(EndFrameStep::EnvironmentDamage {
                            amount: *amount,
                            means: *means,
                            flags: *flags,
                        });
                    }
                    RereleaseEnvEvent::FlagWet(wet) => {
                        wet_flag = Some(*wet);
                        steps.push(EndFrameStep::SetWetFlag(*wet));
                    }
                    RereleaseEnvEvent::Noise => {
                        if let Some(noise) =
                            self.noise_emit(inputs.entity_flags, inputs.body_origin, now)
                        {
                            noises.push(noise);
                            steps.push(EndFrameStep::Noise(noise));
                        }
                    }
                }
            }
            self.state.old_water_level = wf_state.old_water_level;
            self.state.air_finished = wf_state.air_finished;
            self.state.next_drown_time = wf_state.next_drown_time;
            self.state.drown_damage = wf_state.drown_damage;
            self.state.pain_debounce = wf_state.pain_debounce;
            self.state.breather_sound = wf_state.breather_sound;
            self.slime_debounce = wf_state.slime_debounce;
        } else if self.environment {
            let mut water_state = WorldEffectsState {
                old_water_level: self.state.old_water_level,
                air_finished: self.state.air_finished,
                next_drown_time: self.state.next_drown_time,
                drown_damage: self.state.drown_damage,
                pain_debounce: self.state.pain_debounce,
                breather_sound: self.state.breather_sound,
                noclip: self.state.noclip,
                spectator: self.state.spectator,
            };
            let events = q2_world_effects_coined(
                &mut water_state,
                &WorldEffectsInputs {
                    water_level: inputs.water_level,
                    water_type: inputs.water_type,
                    now,
                    health: inputs.health,
                    breather_until: inputs.breather_until,
                    enviro_until: inputs.enviro_until,
                    invulnerability_until: inputs.invulnerability_until,
                },
                randoms.gurp < 0.5,
                randoms.burn < 0.5,
            );
            // Noises execute through the context noise gate at the body
            // origin; generic events are never produced by world effects.
            // The trace keeps the source order across event kinds.
            for env_event in &events {
                match env_event {
                    EnvEvent::Sound { path, channel } => {
                        sounds.push((*path, *channel));
                        steps.push(EndFrameStep::Sound(sound_emit(
                            path,
                            i32::from(*channel),
                            inputs.body_origin,
                        )));
                    }
                    EnvEvent::Damage {
                        amount,
                        means,
                        flags,
                    } => {
                        damages.push((*amount, *means, *flags));
                        steps.push(EndFrameStep::EnvironmentDamage {
                            amount: *amount,
                            means: *means,
                            flags: *flags,
                        });
                    }
                    EnvEvent::FlagWet(wet) => {
                        wet_flag = Some(*wet);
                        steps.push(EndFrameStep::SetWetFlag(*wet));
                    }
                    EnvEvent::Noise => {
                        if let Some(noise) =
                            self.noise_emit(inputs.entity_flags, inputs.body_origin, now)
                        {
                            noises.push(noise);
                            steps.push(EndFrameStep::Noise(noise));
                        }
                    }
                    EnvEvent::Event(_) => {}
                }
            }
            self.state.old_water_level = water_state.old_water_level;
            self.state.air_finished = water_state.air_finished;
            self.state.next_drown_time = water_state.next_drown_time;
            self.state.drown_damage = water_state.drown_damage;
            self.state.pain_debounce = water_state.pain_debounce;
            self.state.breather_sound = water_state.breather_sound;
        }
        let body_angles = {
            let right = right_vector(inputs.view_angles);
            let side = inputs.body_velocity[0] * right[0]
                + inputs.body_velocity[1] * right[1]
                + inputs.body_velocity[2] * right[2];
            let roll = body_roll(side, self.rules.roll_angle, self.rules.roll_speed);
            let pitch = inputs.view_angles[0];
            [
                (if pitch > 180.0 { pitch - 360.0 } else { pitch }) / 3.0,
                inputs.view_angles[1],
                roll * 4.0,
            ]
        };
        steps.push(EndFrameStep::WriteBodyAngles(body_angles));
        let speed = (inputs.body_velocity[0].powi(2) + inputs.body_velocity[1].powi(2)).sqrt();
        if speed < 5.0 {
            self.state.bob_move = 0.0;
            self.state.bob_time = 0.0;
        } else if inputs.grounded {
            self.state.bob_move = bob_move_rate(speed, true);
        }
        self.state.bob_time += self.state.bob_move;
        // `rerelease/players.ts` overrides `fallingDamage` to a no-op:
        // rerelease falling damage runs from `afterClientThink` off
        // `impactDelta` (`live_after_think` / `q2_rerelease_falling_damage`),
        // not from `endFrame`.
        if self.environment && !self.rerelease {
            let outcome = q2_falling_damage(&FallingInputs {
                old_velocity_z: self.state.old_velocity[2],
                velocity_z: inputs.body_velocity[2],
                grounded: inputs.grounded,
                water_level: inputs.water_level,
                animate_q2: inputs.animate_q2,
                landmark_free_fall: self.state.landmark_free_fall,
                now,
                in_deathmatch_noflag: inputs.in_deathmatch_noflag,
                health: inputs.health,
                noclip: self.state.noclip,
                spectator: self.state.spectator,
                prev_fall_value: self.state.fall_value,
                prev_fall_time: self.state.fall_time,
            });
            if let Some(event) = outcome.event {
                self.state.event = event.to_string();
            }
            self.state.fall_value = outcome.fall_value;
            self.state.fall_time = outcome.fall_time;
            if let Some(debounce) = outcome.pain_debounce {
                self.state.pain_debounce = debounce;
            }
            if let Some((amount, means)) = outcome.damage {
                damages.push((amount, means, 0));
                steps.push(EndFrameStep::EnvironmentDamage {
                    amount,
                    means,
                    flags: 0,
                });
            }
            self.state.landmark_free_fall = outcome.landmark_free_fall;
            if let Some(noise_time) = outcome.landmark_noise_time {
                self.state.landmark_noise_time = noise_time;
            }
        }
        let mut feedback_state = DamageFeedbackState {
            damage_blood: self.state.damage_blood,
            damage_armor: self.state.damage_armor,
            damage_power_armor: self.state.damage_power_armor,
            damage_knockback: self.state.damage_knockback,
            damage_from: self.state.damage_from,
            damage_alpha: self.state.damage_alpha,
            damage_blend: self.state.damage_blend,
            damage_pitch: self.state.damage_pitch,
            damage_roll: self.state.damage_roll,
            damage_time: self.state.damage_time,
            pain_debounce: self.state.pain_debounce,
            animation_priority: self.state.animation_priority,
            animation_end: self.state.animation_end,
            god: self.state.god,
            invulnerability_until: inputs.invulnerability_until,
        };
        let feedback = q2_damage_feedback(
            &mut feedback_state,
            self.pain_index,
            inputs.animate_q2,
            inputs.ducked,
            inputs.health,
            inputs.body_origin,
            inputs.view_angles,
            now,
            randoms.pain,
        );
        self.pain_index = feedback.pain_index;
        self.state.damage_alpha = feedback_state.damage_alpha;
        self.state.damage_blend = feedback_state.damage_blend;
        self.state.damage_pitch = feedback_state.damage_pitch;
        self.state.damage_roll = feedback_state.damage_roll;
        self.state.damage_time = feedback_state.damage_time;
        self.state.pain_debounce = feedback_state.pain_debounce;
        self.state.animation_priority = feedback_state.animation_priority;
        self.state.animation_end = feedback_state.animation_end;
        self.state.damage_blood = 0.0;
        self.state.damage_armor = 0.0;
        self.state.damage_power_armor = 0.0;
        self.state.damage_knockback = 0.0;
        if let Some((first, _)) = feedback.pain_frame {
            self.frame = first;
        }
        if let Some(path) = &feedback.pain_sound {
            steps.push(EndFrameStep::Sound(sound_emit(
                path,
                crate::q2_view::PAIN_SOUND_CHANNEL,
                inputs.body_origin,
            )));
        }
        let mut build_state = self.build_view_state();
        let build_inputs = self.build_view_inputs(inputs, feedback.flashes);
        let view = q2_build_view(&mut build_state, &build_inputs, inputs.rules);
        self.apply_build_view(&build_state, &view);
        if let Some(path) = view.power_sound {
            steps.push(EndFrameStep::Sound(sound_emit(
                path,
                crate::q2_view::POWER_SOUND_CHANNEL,
                inputs.body_origin,
            )));
        }
        steps.push(EndFrameStep::View(view.clone()));
        let cycle =
            crate::q2_view::bob_cycle(crate::q2_view::bob_time(inputs.ducked, self.state.bob_time));
        if self.state.event.is_empty()
            && inputs.grounded
            && speed > 225.0
            && (self.state.bob_time + self.state.bob_move).trunc() as i64 != cycle
        {
            self.state.event = "q2:footstep".to_string();
        }
        let (entity_event, effect_event, pending_effect) = if self.state.event.is_empty() {
            (None, None, None)
        } else {
            let pending = std::mem::take(&mut self.state.event);
            match event_code(&pending) {
                Some(code) => {
                    steps.push(EndFrameStep::EntityEvent(code));
                    (Some(code), None, None)
                }
                None => {
                    let emit = effect_emit(&pending, inputs.body_origin);
                    steps.push(EndFrameStep::Effect(emit.clone()));
                    (None, Some(pending), Some(emit))
                }
            }
        };
        let (effects, render) = q2_effects(
            Q2EffectsInput {
                health: inputs.health,
                power_armor_time: self.state.power_armor_time,
                power_armor_kind: inputs.power_armor_kind,
                quad_until: inputs.quad_until,
                invuln_until: inputs.invulnerability_until,
                invis_until: inputs.invis_until,
                god: self.state.god,
                ctf: false,
                framenum: 0,
            },
            now,
        );
        self.effects = effects;
        self.render_flags = (if self.rerelease { 32768 } else { 0 }) | render;
        let desired_loop = q2_loop_sound(
            inputs.water_level,
            inputs.water_type,
            inputs.weapon_name,
            &inputs.weapon_loop,
        );
        let loop_change = q2_client_loop(&self.state.loop_sound.clone(), desired_loop);
        self.state.loop_sound = loop_change.loop_sound.clone();
        let loop_emits =
            loop_sound_emits(&loop_change.stop, &loop_change.start, inputs.body_origin);
        for emit in &loop_emits {
            steps.push(EndFrameStep::Sound(emit.clone()));
        }
        if inputs.animate_q2 && !self.state.gibbed {
            let mut anim = Q2AnimState {
                priority: self.state.animation_priority,
                duck: self.state.animation_duck,
                run: self.state.animation_run,
                end: self.state.animation_end,
            };
            crate::q2_view::advance_q2_player_animation(
                &mut anim,
                &mut self.frame,
                inputs.grounded,
                inputs.ducked,
                speed != 0.0,
            );
            self.state.animation_priority = anim.priority;
            self.state.animation_duck = anim.duck;
            self.state.animation_run = anim.run;
            self.state.animation_end = anim.end;
        }
        self.state.old_velocity = inputs.body_velocity;
        let show = self.show_emit_default();
        steps.push(EndFrameStep::Show(show.clone()));
        EndFrameApplicationPlan {
            outcome: CharacterEndFrameOutcome {
                view,
                body_angles,
                entity_event,
                effect_event,
                sounds,
                damages,
                wet_flag,
                pain_sound_severity: feedback.pain_sound_severity,
                loop_stop: loop_change.stop,
                loop_start: loop_change.start,
                view_height: self.view_height,
                noises,
                effect_emit: pending_effect,
                loop_emits,
                show: Some(show),
            },
            steps,
        }
    }

    fn build_view_state(&self) -> BuildViewState {
        BuildViewState {
            bob_time: self.state.bob_time,
            damage_time: self.state.damage_time,
            damage_pitch: self.state.damage_pitch,
            damage_roll: self.state.damage_roll,
            fall_time: self.state.fall_time,
            fall_value: self.state.fall_value,
            old_view_angles: self.state.old_view_angles,
            damage_alpha: self.state.damage_alpha,
            bonus_alpha: self.state.bonus_alpha,
            damage_blend: self.state.damage_blend,
            fov: self.state.fov,
            score: self.state.score,
            selected_item: self.state.selected_item.clone(),
            spectator: self.state.spectator,
            show_scores: self.state.show_scores,
            show_help: self.state.show_help,
            show_inventory: self.state.show_inventory,
            killer_yaw: self.state.killer_yaw,
            dead: self.state.dead,
        }
    }

    fn build_view_inputs(&self, inputs: &CharacterEndFrameInputs, flashes: i32) -> BuildViewInputs {
        BuildViewInputs {
            view_angles: inputs.view_angles,
            body_origin: inputs.body_origin,
            velocity: inputs.body_velocity,
            ducked: inputs.ducked,
            grounded: inputs.grounded,
            contents: inputs.contents,
            recoil: inputs.recoil,
            view_height: self.view_height,
            kick_angles: inputs.kick_angles,
            health: inputs.health,
            flashes,
            armor_regular_points: inputs.armor_regular_points,
            armor_powered_cells: inputs.armor_powered_cells,
            armor_has_powered: inputs.armor_has_powered,
            ammo_count: inputs.ammo_count,
            quad_until: inputs.quad_until,
            invuln_until: inputs.invulnerability_until,
            enviro_until: inputs.enviro_until,
            breather_until: inputs.breather_until,
            now: inputs.now,
            intermission: inputs.intermission,
            deathmatch: inputs.deathmatch,
        }
    }

    fn apply_build_view(&mut self, state: &BuildViewState, view: &crate::q2_view::BuildViewOutput) {
        self.state.damage_alpha = view.next_damage_alpha;
        self.state.bonus_alpha = view.next_bonus_alpha;
        self.state.damage_pitch = state.damage_pitch;
        self.state.damage_roll = state.damage_roll;
        self.state.old_view_angles = view.angles;
    }
}

// ---------------------------------------------------------------------------
// End-frame application trace (`character.ts` `endFrame` as one ordered
// plan, mirroring `DieStep`): world-effect sounds/damages/noises and the
// wet-flag write, the body-angles write, falling damage, the pain sound,
// the powerup warning beep, the view emit, the entity-event/effect emit,
// loop stop/start sounds, and the closing show — in source emit order.
// `end_frame` returns only the bag outcome; `end_frame_application`
// returns both, so a live host replays the frame without re-deriving the
// interleaving (the bag outcome cannot: it drops the executed pain and
// power sound paths and loses cross-kind world-effect order).
// ---------------------------------------------------------------------------

/// Host random draws consumed by one `endFrame`, in source call order:
/// the world-effects gurp coin (`random() < 0.5` picks `*gurp2.wav`, else
/// `*gurp1.wav`), the lava burn coin (`player/burn2.wav` / `burn1.wav`),
/// and the damage-feedback pain variant (`floor(random * 2) + 1`). The
/// all-zero default reproduces the deterministic picks `end_frame` used
/// before this trace (gurp2, burn2, pain variant 1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EndFrameRandoms {
    pub gurp: f64,
    pub burn: f64,
    pub pain: f64,
}

/// One ordered step of the `endFrame` body/presentation application.
#[derive(Clone, Debug, PartialEq)]
pub enum EndFrameStep {
    /// Sound emission at the body origin (`game.sound` world/pain/power
    /// sounds and the client-effects loop stop/start records, channel 0).
    Sound(SoundEmit),
    /// `host.environmentDamage(actor, amount, means, flags)`.
    EnvironmentDamage { amount: i32, means: i32, flags: i32 },
    /// Player noise that passed the context noise gate (`host.noise`).
    Noise(NoiseEmit),
    /// Wet-flag write: `entity.flags |= 8` on water entry (true),
    /// `entity.flags &= ~8` on exit (false).
    SetWetFlag(bool),
    /// Body-angles write (`host.bodies.write(actor, { ...body, angles })`;
    /// the source does not link after this write).
    WriteBodyAngles([f64; 3]),
    /// `host.view(actor.id, view)` with the built player view.
    View(crate::q2_view::BuildViewOutput),
    /// `host.emit({ kind: "entity-event", event })`.
    EntityEvent(i32),
    /// `host.emit({ kind: "effect", ... })` for state events without an
    /// entity-event code.
    Effect(EffectEmit),
    /// `show()` model emission (absent on intermission).
    Show(ModelEmit),
}

/// `endFrame` outcome plus its ordered body/presentation application
/// trace. The outcome bags (`sounds`, `damages`, `noises`, `loop_emits`,
/// `show`) duplicate the corresponding steps for bag-style hosts, exactly
/// as `DieApplicationPlan` duplicates its gibs; `steps` is the only
/// source-ordered record and the only carrier of the pain and power
/// sound emissions.
#[derive(Clone, Debug, PartialEq)]
pub struct EndFrameApplicationPlan {
    pub outcome: CharacterEndFrameOutcome,
    pub steps: Vec<EndFrameStep>,
}
