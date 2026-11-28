// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack stalker/carrier/widow kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/stalker.ts`, `carrier.ts`, and
//! `widow.ts` / `widow2.ts`. Besides species stats and chance helpers,
//! this holds the live `createStalkerDefinition` /
//! `createCarrierDefinition` behavior (jump/heal/shoot/swing, run/
//! attack/pain/die and the `Carrier*` callbacks) as pure host-plan
//! kernels. AI wiring, trace calls, weapons, sounds and state stamps
//! stay host-bound (see the per-section HOST REMAINDER notes).

/// Stalker species stats.
pub const STALKER_HEALTH: f64 = 250.0;
pub const STALKER_GIB: f64 = -50.0;
pub const STALKER_MASS: f64 = 250.0;
pub const STALKER_SCALE: f64 = 1.0;
pub const STALKER_MODEL: &str = "models/monsters/stalker/tris.md2";
pub const STALKER_CLASSNAME: &str = "monster_stalker";
pub const STALKER_KIND: &str = "stalker";
pub const STALKER_INITIAL_MOVE: &str = "stalker_move_stand";
/// Stalker pounce beyond 256 units; jump chance tiers.
pub const STALKER_POUNCE: f64 = 256.0;
/// Stalker attack chances: `0.2 + 0.1 * skill`, `0.3 + 0.1 * skill`,
/// `0.4 + 0.1 * skill`.
pub fn stalker_chance(base: f64, skill: i32) -> f64 {
    base + 0.1 * skill as f64
}

/// Carrier species stats.
pub const CARRIER_HEALTH: f64 = 2000.0;
pub const CARRIER_GIB: f64 = -200.0;
pub const CARRIER_MASS: f64 = 1000.0;
pub const CARRIER_SCALE: f64 = 1.0;
pub const CARRIER_MODEL: &str = "models/monsters/carrier/tris.md2";
pub const CARRIER_CLASSNAME: &str = "monster_carrier";
pub const CARRIER_KIND: &str = "carrier";
pub const CARRIER_INITIAL_MOVE: &str = "carrier_move_stand";
/// Carrier spawn child mass (100).
pub const CARRER_CHILD_MASS: f64 = 100.0;
/// Carrier rail ranges: close 125 (80% mg), mid 600.
pub const CARRIER_CLOSE: f64 = 125.0;
pub const CARRIER_MID: f64 = 600.0;
/// Carrier melee within 80; jump chance tiers 0.4/0.8/0.5.
pub const CARRIER_MELEE: f64 = 80.0;

/// Widow species stats (`m_rogue_widow.h:180`: `MODEL_SCALE = 2.0`).
pub const WIDOW_HEALTH: f64 = 2000.0;
pub const WIDOW_GIB: f64 = -5000.0;
pub const WIDOW_MASS: f64 = 1500.0;
pub const WIDOW_SCALE: f64 = 2.0;
pub const WIDOW_MODEL: &str = "models/monsters/blackwidow/tris.md2";
pub const WIDOW_CLASSNAME: &str = "monster_widow";
pub const WIDOW_KIND: &str = "widow";
pub const WIDOW_INITIAL_MOVE: &str = "widow_move_stand";
/// Widow spawn slots gate (>= 2) and spawn range (> 150).
pub const WIDOW_SPAWN_SLOTS: i32 = 2;
pub const WIDOW_SPAWN_RANGE: f64 = 150.0;
/// Widow attack chance: standing 0.4, else 0.8/0.7/0.6/0.5 by range.
pub fn widow_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if distance < 80.0 {
        0.8
    } else if distance < 500.0 {
        0.7
    } else if distance < 1000.0 {
        0.6
    } else {
        0.5
    }
}
/// Widow pain check: damage < 75 -> 0.6 - 0.2*skill, else 0.75 - 0.1*skill.
pub fn widow_pain_chance(damage: f64, skill: i32) -> f64 {
    if damage < 75.0 {
        0.6 - 0.2 * skill as f64
    } else {
        0.75 - 0.1 * skill as f64
    }
}
/// Widow2 species stats (`m_rogue_widow2.h:137`: `MODEL_SCALE = 2.0`).
pub const WIDOW2_HEALTH: f64 = 2800.0;
pub const WIDOW2_GIB: f64 = -900.0;
pub const WIDOW2_MASS: f64 = 2500.0;
pub const WIDOW2_SCALE: f64 = 2.0;
pub const WIDOW2_MODEL: &str = "models/monsters/blackwidow2/tris.md2";
pub const WIDOW2_CLASSNAME: &str = "monster_widow2";
pub const WIDOW2_KIND: &str = "widow2";
pub const WIDOW2_INITIAL_MOVE: &str = "widow2_move_stand";
/// Widow2 tongue range (300); pre-beam chance 0.75.
pub const WIDOW2_TONGUE_RANGE: f64 = 300.0;
pub const WIDOW2_BEAM_CHANCE: f64 = 0.75;

// ---------------------------------------------------------------------------
// Live `createCarrierDefinition` behavior (`carrier.ts`).
//
// HOST REMAINDER (documented, not faked): `game.host.trace`/`random`/
// `weapons`/`sound`/`combat`, `createRogueMonster`, live state stamps
// (`wait`, `timestamp`, `pos1`, `intent`) and `setMove` stay host-bound.
// Every decision below is pure TS logic over explicit inputs; the host
// performs the recorded effects from the returned plans.
// `random` parameters are the host's `game.host.random()` draws, in TS
// draw order (caller passes one `f64` per `random()` call).
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Carrier flyer spawn-estimate bounds (`flyerBounds`).
pub const CARRIER_CHILD_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 16.0]);
/// Carrier spawn probe offset (`{ x: 105, y: 0, z: -58 }`).
pub const CARRIER_SPAWN_OFFSET: Vec3 = [105.0, 0.0, -58.0];
/// Carrier spawn probe radius (`32`).
pub const CARRIER_SPAWN_RADIUS: f64 = 32.0;
/// Carrier spawn child classname/kind.
pub const CARRIER_CHILD_CLASSNAME: &str = "monster_flyer";
/// Carrier spawn child grown as a kamikaze when `time == 2`.
pub const CARRIER_KAMIKAZE_CLASSNAME: &str = "monster_kamikaze";
/// Carrier rocket predictive-roll chance (`0.5`).
pub const CARRIER_ROCKET_PREDICT_CHANCE: f64 = 0.5;
/// Carrier rocket flash base (`191`).
pub const CARRIER_ROCKET_FLASH: i32 = 191;
/// Carrier grenade flash (`140`); effect flash (`53`).
pub const CARRIER_GRENADE_FLASH: i32 = 140;
/// Carrier grenade effect flash (`53`).
pub const CARRIER_GRENADE_EFFECT_FLASH: i32 = 53;
/// Carrier machine-gun flash base, normal / manual-steering (`138` / `152`).
pub const CARRIER_MG_FLASH: i32 = 138;
/// Carrier machine-gun flash base, manual steering.
pub const CARRIER_MG_FLASH_STEERED: i32 = 152;
/// Carrier rail flash (`147`).
pub const CARRIER_RAIL_FLASH: i32 = 147;
/// Carrier rocket `fireRocket` payload: damage, predicted-speed,
/// plain-speed, radius, knockback.
pub const CARRIER_ROCKET_DAMAGE: i32 = 50;
/// Carrier rocket predicted speed (`750`).
pub const CARRIER_ROCKET_SPEED: f64 = 750.0;
/// Carrier rocket plain speed (`500`).
pub const CARRIER_ROCKET_SPEED_PLAIN: f64 = 500.0;
/// Carrier rocket radius (`70`) and knockback (`50`).
pub const CARRIER_ROCKET_RADIUS: i32 = 70;
/// Carrier rocket knockback.
pub const CARRIER_ROCKET_KNOCKBACK: i32 = 50;
/// Carrier machine-gun `fireBullet` payload: damage, knockback,
/// speed, range, spread (`0`).
pub const CARRIER_MG_DAMAGE: i32 = 6;
/// Carrier machine-gun knockback (`4`).
pub const CARRIER_MG_KNOCKBACK: i32 = 4;
/// Carrier machine-gun speed (`900`) and range (`500`).
pub const CARRIER_MG_SPEED: f64 = 900.0;
/// Carrier machine-gun range.
pub const CARRIER_MG_RANGE: f64 = 500.0;
/// Carrier machine-gun target-velocity bias per gun (`±0.2`).
pub const CARRIER_MG_BIAS: f64 = 0.2;
/// Carrier grenade `fireGrenade` payload: damage, speed, delay,
/// radius, flags (`false, false, true`).
pub const CARRIER_GRENADE_DAMAGE: i32 = 50;
/// Carrier grenade speed (`600`).
pub const CARRIER_GRENADE_SPEED: f64 = 600.0;
/// Carrier grenade delay (`2.5`) and radius (`90`).
pub const CARRIER_GRENADE_DELAY: f64 = 2.5;
/// Carrier grenade radius.
pub const CARRIER_GRENADE_RADIUS: i32 = 90;
/// Carrier rail `fireRail` payload: damage, duration (`50`, `100`).
pub const CARRIER_RAIL_DAMAGE: i32 = 50;
/// Carrier rail duration.
pub const CARRIER_RAIL_DURATION: i32 = 100;
/// Carrier rail cooldown stamp (`attackFinished = now + 3`).
pub const CARRIER_RAIL_COOLDOWN: f64 = 3.0;
/// Carrier coop-check retarget delay (`wait = now + 2`).
pub const CARRIER_COOP_DELAY: f64 = 2.0;
/// Carrier `checkAttack` back/below retarget delay (`wait = now + 2`).
pub const CARRIER_RETARGET_DELAY: f64 = 2.0;
/// Carrier pain throttle (`painTime = now + 5`).
pub const CARRIER_PAIN_DELAY: f64 = 5.0;
/// Carrier pain damage tiers the sound and move (`10`, `30`).
pub const CARRIER_PAIN_SMALL: f64 = 10.0;
/// Carrier pain heavy tier.
pub const CARRIER_PAIN_MEDIUM: f64 = 30.0;
/// Carrier spawn-grow cadence (`0.5`).
pub const CARRIER_SPAWN_PERIOD: f64 = 0.5;
/// Carrier grenade cadence (`0.4`).
pub const CARRIER_GRENADE_PERIOD: f64 = 0.4;
/// Carrier spawn wind-down (`2.0_sec` in Rerelease `m_rogue_carrier.cpp`).
pub const CARRIER_SPAWN_WINDOW: f64 = 2.0;
/// Carrier grenade re-attack window (`timestamp + 1.3`).
pub const CARRIER_REATTACK_WINDOW: f64 = 1.3;
/// Carrier spawn alignment tolerance (`0.1`).
pub const CARRIER_YAW_TOLERANCE: f64 = 0.1;
/// Carrier spawn yaw steer rate (`30` per step).
pub const CARRIER_YAW_STEP: f64 = 30.0;
/// Carrier `carrier_spawn_check` hold frame (`spawn08` index `51`).
pub const CARRIER_SPAWN_FRAME: i32 = 51;
/// Carrier relation thresholds (`0.3` front/back, `0.95` below).
pub const CARRIER_RELATION_FRONT: f64 = 0.3;
/// Carrier below threshold.
pub const CARRIER_RELATION_BELOW: f64 = 0.95;
/// Carrier corpse bounds (`finishCorpse`).
pub const CARRIER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-56.0, -56.0, 0.0], [56.0, 56.0, 80.0]);
/// Carrier sounds (`sight`, `pain`, `death`, `spawn`, `rail`).
pub const CARRIER_SIGHT_SOUND: &str = "carrier/sight.wav";
/// Carrier small pain sound.
pub const CARRIER_PAIN_SMALL_SOUND: &str = "carrier/pain_sm.wav";
/// Carrier medium pain sound.
pub const CARRIER_PAIN_MEDIUM_SOUND: &str = "carrier/pain_md.wav";
/// Carrier large pain sound.
pub const CARRIER_PAIN_LARGE_SOUND: &str = "carrier/pain_lg.wav";
/// Carrier death sound.
pub const CARRIER_DEATH_SOUND: &str = "carrier/death.wav";
/// Carrier spawn sound.
pub const CARRIER_SPAWN_SOUND: &str = "medic_commander/monsterspawn1.wav";
/// Carrier rail sound.
pub const CARRIER_RAIL_SOUND: &str = "gladiator/railgun.wav";
/// Carrier engine loop (`initialize`).
pub const CARRIER_ENGINE_SOUND: &str = "bosshovr/bhvengn1.wav";

/// `relation`: front/back/below from the forward dot and the
/// z-component of the direction to the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierRelation {
    pub front: bool,
    pub back: bool,
    pub below: bool,
}

/// `relation` from the normalized direction to the target and the
/// forward dot product (`forward > 0.3` front, `< -0.3` back,
/// `-dir.z > 0.95` below).
pub fn carrier_relation(dir: Vec3, forward: f64) -> CarrierRelation {
    CarrierRelation {
        front: forward > CARRIER_RELATION_FRONT,
        back: forward < -CARRIER_RELATION_FRONT,
        below: -dir[2] > CARRIER_RELATION_BELOW,
    }
}

/// `run`: `standGround` keeps the stand move, else the run move.
/// `holdFrame` is cleared on both lanes.
pub fn carrier_run_move(stand_ground: bool) -> &'static str {
    if stand_ground {
        "carrier_move_stand"
    } else {
        "carrier_move_run"
    }
}

/// `railMove`: the rail sound plus the rail move.
pub fn carrier_rail_move() -> &'static str {
    "carrier_move_attack_rail"
}

/// `CarrierRail` direction: `normalize(pos1 - start)` (the saved
/// eye from `CarrierSaveLoc`, fired at flash `147` with damage
/// `50`, duration `100`).
pub fn carrier_rail_direction(pos1: Vec3, start: Vec3) -> Vec3 {
    let d = [pos1[0] - start[0], pos1[1] - start[1], pos1[2] - start[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [d[0] / len, d[1] / len, d[2] / len]
    }
}

/// `CarrierRail` cooldown: `attackFinished = now + 3`.
pub fn carrier_rail_cooldown(now: f64) -> f64 {
    now + CARRIER_RAIL_COOLDOWN
}

/// Carrier rocket predictive lane: the target is the player and the
/// `0.5` roll succeeds (`predictive = isPlayer(enemy) && random() < 0.5`).
pub fn carrier_rocket_predictive(is_player: bool, random: f64) -> bool {
    is_player && random < CARRIER_ROCKET_PREDICT_CHANCE
}

/// Carrier rocket shot `index` (0..4): flash, right-spread and
/// predictive angle (`-0.3 + index * 0.15`).
pub fn carrier_rocket_flash(index: i32) -> i32 {
    CARRIER_ROCKET_FLASH + index
}

/// Carrier rocket right-spread per shot (`[0.4, 0.025, -0.025, -0.4]`).
pub fn carrier_rocket_spread(index: i32) -> f64 {
    match index {
        0 => 0.4,
        1 => 0.025,
        2 => -0.025,
        _ => -0.4,
    }
}

/// Carrier predictive angle per shot (`-0.3 + index * 0.15`).
pub fn carrier_rocket_angle(index: i32) -> f64 {
    -0.3 + index as f64 * 0.15
}

/// Carrier rocket lowered shots (`index == 0 || index == 3` drops the
/// aim `z` by `15`).
pub fn carrier_rocket_lowered(index: i32) -> bool {
    index == 0 || index == 3
}

/// Carrier rocket speed by lane (`750` predictive, `500` plain).
pub fn carrier_rocket_speed(predictive: bool) -> f64 {
    if predictive {
        CARRIER_ROCKET_SPEED
    } else {
        CARRIER_ROCKET_SPEED_PLAIN
    }
}

/// Carrier machine-gun flash for one gun leg (`manualSteering ? 152 : 138`
/// plus `1` for the right gun).
pub fn carrier_mg_flash(manual_steering: bool, right_gun: bool) -> i32 {
    (if manual_steering {
        CARRIER_MG_FLASH_STEERED
    } else {
        CARRIER_MG_FLASH
    }) + right_gun as i32
}

/// Carrier machine-gun target-velocity bias per gun leg
/// (right `+0.2`, left `-0.2`).
pub fn carrier_mg_bias(right_gun: bool) -> f64 {
    if right_gun {
        CARRIER_MG_BIAS
    } else {
        -CARRIER_MG_BIAS
    }
}

/// `machineGun`: the two gun legs (left, then right) the host fires
/// in order, each `6` damage / `4` knockback / `900` speed / `500`
/// range at the enemy eye plus the velocity bias.
pub fn carrier_machine_gun_legs(manual_steering: bool) -> [i32; 2] {
    [
        carrier_mg_flash(manual_steering, false),
        carrier_mg_flash(manual_steering, true),
    ]
}

/// Carrier spawn clock: `trunc((now + 0.1 - timestamp) / 0.5)`.
pub fn carrier_spawn_time(now: f64, timestamp: f64) -> i32 {
    ((now + 0.1 - timestamp) / CARRIER_SPAWN_PERIOD).trunc() as i32
}

/// Carrier spawn child weighted selection (`m_rogue_carrier.cpp`: 75% flyer / 25% kamikaze).
pub fn carrier_spawn_child_weighted(random: f64) -> &'static str {
    if random < 0.75 {
        CARRIER_CHILD_CLASSNAME
    } else {
        CARRIER_KAMIKAZE_CLASSNAME
    }
}

/// Carrier spawn child by `time` (legacy helper; Rerelease uses [`carrier_spawn_child_weighted`]).
pub fn carrier_spawn_child(time: i32) -> &'static str {
    if time == 2 {
        CARRIER_KAMIKAZE_CLASSNAME
    } else {
        CARRIER_CHILD_CLASSNAME
    }
}

/// Carrier spawn child `attackState` by `time`: `1`/`3` slide
/// (`flyer_move_attack3`, lefty on `3`), `2` charges straight as a
/// kamikaze (`flyer_move_kamikaze`, mass `100`); other times the
/// child keeps its default attack (host still stamps `spawnedBy`,
/// `doNotCount`, `ignoreShots`, `commander`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierSpawnAttack {
    pub attack_state: Option<&'static str>,
    pub move_name: Option<&'static str>,
    pub lefty: bool,
    pub charge_mass: bool,
}

/// `spawn` child attack stamp by `time` (see [`CarrierSpawnAttack`]).
pub fn carrier_spawn_attack(time: i32) -> CarrierSpawnAttack {
    if time == 1 || time == 3 {
        CarrierSpawnAttack {
            attack_state: Some("sliding"),
            move_name: Some("flyer_move_attack3"),
            lefty: time == 3,
            charge_mass: false,
        }
    } else if time == 2 {
        CarrierSpawnAttack {
            attack_state: Some("straight"),
            move_name: Some("flyer_move_kamikaze"),
            lefty: false,
            charge_mass: true,
        }
    } else {
        CarrierSpawnAttack {
            attack_state: None,
            move_name: None,
            lefty: false,
            charge_mass: false,
        }
    }
}

/// `spawn` kamikaze charge stamp: only `time == 2` sets
/// `charging = true` on the child (the `mass = 100` kamikaze lane;
/// `time == 1`/`3` slide without charging).
pub fn carrier_spawn_charging(time: i32) -> bool {
    time == 2
}

/// Carrier `initialize` monster slots (`m_rogue_carrier.cpp`: `3 + floor(3 * skill / 2)` -> `3/4/6/7`).
pub fn carrier_monster_slots(skill: i32) -> i32 {
    3 + (3.0 * skill as f64 / 2.0).floor() as i32
}

/// Carrier `initialize` health: `max(2000, 2000 + 1000 * (skill - 1))`
/// plus `500 * skill` in coop.
pub fn carrier_initialize_hp(skill: i32, coop: bool) -> f64 {
    let base = (2000.0 + 1000.0 * (skill - 1) as f64).max(2000.0);
    if coop {
        base + 500.0 * skill as f64
    } else {
        base
    }
}

/// Carrier `initialize` host plan: health, `laserImmune`,
/// `ignoreShots`, monster slots and the engine loop sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierInitializePlan {
    pub health: f64,
    pub laser_immune: bool,
    pub ignore_shots: bool,
    pub monster_slots: i32,
    pub sound: &'static str,
}

/// Carrier `initialize` plan (see [`CarrierInitializePlan`]).
pub fn carrier_initialize(skill: i32, coop: bool) -> CarrierInitializePlan {
    CarrierInitializePlan {
        health: carrier_initialize_hp(skill, coop),
        laser_immune: true,
        ignore_shots: true,
        monster_slots: carrier_monster_slots(skill),
        sound: CARRIER_ENGINE_SOUND,
    }
}

/// Carrier `attack` outcome: the move the host sets plus the
/// `pos1 = enemyEye` save the long-range rail lane performs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierAttackPlan {
    pub move_name: &'static str,
    /// Long-range rail lane (eye saved into `pos1` before railMove).
    pub save_pos1: bool,
}

/// Carrier `attack` host plan.
///
/// `bad_area` covers `services.badArea(...)`, `blind` covers
/// `attackState == "blind"`, `ready` covers
/// `now >= attackFinished`, `relation` is the [`carrier_relation`]
/// result for the enemy, and `random` is the single
/// `game.host.random()` draw (`luck`), drawn after the `0.1` roll in
/// the bad-area / no-direction lanes.
pub fn carrier_attack(
    bad_area: bool,
    blind: bool,
    ready: bool,
    relation: CarrierRelation,
    distance: f64,
    monster_slots: i32,
    random: f64,
) -> CarrierAttackPlan {
    if bad_area {
        if relation.back || relation.below {
            return CarrierAttackPlan {
                move_name: "carrier_move_attack_rocket",
                save_pos1: false,
            };
        }
        return CarrierAttackPlan {
            move_name: if random < 0.1 || !ready {
                "carrier_move_attack_pre_mg"
            } else {
                carrier_rail_move()
            },
            save_pos1: false,
        };
    }
    if blind {
        return CarrierAttackPlan {
            move_name: "carrier_move_spawn",
            save_pos1: false,
        };
    }
    if !relation.back && !relation.front && !relation.below {
        return CarrierAttackPlan {
            move_name: if random < 0.1 || !ready {
                "carrier_move_attack_pre_mg"
            } else {
                carrier_rail_move()
            },
            save_pos1: false,
        };
    }
    if relation.front {
        if distance <= CARRIER_CLOSE {
            return CarrierAttackPlan {
                move_name: if random < 0.8 || !ready {
                    "carrier_move_attack_pre_mg"
                } else {
                    carrier_rail_move()
                },
                save_pos1: false,
            };
        }
        if distance < CARRIER_MID {
            let move_name = if monster_slots > 2 {
                if random <= 0.2 {
                    "carrier_move_attack_pre_mg"
                } else if random <= 0.4 {
                    "carrier_move_attack_pre_gren"
                } else if random <= 0.7 && ready {
                    carrier_rail_move()
                } else {
                    "carrier_move_spawn"
                }
            } else if random <= 0.3 {
                "carrier_move_attack_pre_mg"
            } else if random <= 0.65 {
                "carrier_move_attack_pre_gren"
            } else if ready {
                carrier_rail_move()
            } else {
                "carrier_move_attack_pre_mg"
            };
            return CarrierAttackPlan {
                move_name,
                save_pos1: false,
            };
        }
        if monster_slots > 2 {
            if random < 0.3 {
                return CarrierAttackPlan {
                    move_name: "carrier_move_attack_pre_mg",
                    save_pos1: false,
                };
            }
            if random < 0.65 && ready {
                return CarrierAttackPlan {
                    move_name: carrier_rail_move(),
                    save_pos1: true,
                };
            }
            return CarrierAttackPlan {
                move_name: "carrier_move_spawn",
                save_pos1: false,
            };
        }
        return CarrierAttackPlan {
            move_name: if random < 0.45 || !ready {
                "carrier_move_attack_pre_mg"
            } else {
                carrier_rail_move()
            },
            save_pos1: false,
        };
    }
    // Reachable only with `back || below` set (the above lanes cover
    // the rest); TS returns the rocket move, with `undefined` as the
    // unreachable fallback.
    CarrierAttackPlan {
        move_name: "carrier_move_attack_rocket",
        save_pos1: false,
    }
}

/// Carrier `checkAttack` outcome. `blind` covers the blocked-trace
/// stamp (`attackState = "blind"`); `call_attack` covers the
/// back/below immediate retarget (the host then calls `attack()` and
/// the `0.6` sliding roll applies); `missile` covers the long-range
/// roll (`attackState = "missile"`); `reposition` covers the
/// `flags & 1` sliding/straight roll after a false return.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierCheckAttack {
    pub handled: bool,
    pub blind: bool,
    pub call_attack: bool,
    pub missile: bool,
    pub reposition: bool,
    pub blocked_refused: bool,
}

/// Carrier `checkAttack` host plan.
///
/// `trace_blocked` covers the eye trace hitting something other
/// than the enemy; `is_player` + `monster_slots > 2` turns that into
/// `blind`; `solid_none` covers `solid === "none"` (TS refuses
/// when `solid !== "none" || fraction < 1`); `now_ready`
/// covers `now >= wait` for the back/below retarget (the host also
/// stamps `wait = now + 2`); `distance` is the target distance;
/// `stand_ground` picks the missile roll (`0.4` standing, `0.8`
/// under `1000`, else `0.5`); `flags_1` covers `flags & 1`.
/// `random` is the missile-roll draw and `random2` the
/// sliding/straight draw, in TS order (missile first, then the
/// retarget/reposition flip as drawn).
pub fn carrier_check_attack(
    trace_blocked: bool,
    is_player: bool,
    monster_slots: i32,
    solid_none: bool,
    trace_fraction: f64,
    relation: CarrierRelation,
    now_ready: bool,
    distance: f64,
    stand_ground: bool,
    flags_1: bool,
    random: f64,
    random2: f64,
) -> CarrierCheckAttack {
    if trace_blocked {
        if is_player && monster_slots > 2 {
            return CarrierCheckAttack {
                handled: true,
                blind: true,
                call_attack: false,
                missile: false,
                reposition: false,
                blocked_refused: false,
            };
        }
        if !solid_none || trace_fraction < 1.0 {
            return CarrierCheckAttack {
                handled: false,
                blind: false,
                call_attack: false,
                missile: false,
                reposition: false,
                blocked_refused: true,
            };
        }
    }
    if (relation.back || (!relation.front && relation.below)) && now_ready {
        return CarrierCheckAttack {
            handled: true,
            blind: false,
            call_attack: true,
            missile: false,
            reposition: false,
            blocked_refused: false,
        };
    }
    if distance < CARRIER_MELEE {
        return CarrierCheckAttack {
            handled: true,
            blind: false,
            call_attack: false,
            missile: true,
            reposition: false,
            blocked_refused: false,
        };
    }
    let roll = if stand_ground {
        0.4
    } else if distance < 1000.0 {
        0.8
    } else {
        0.5
    };
    if random < roll || solid_none {
        return CarrierCheckAttack {
            handled: true,
            blind: false,
            call_attack: false,
            missile: true,
            reposition: false,
            blocked_refused: false,
        };
    }
    CarrierCheckAttack {
        handled: false,
        blind: false,
        call_attack: false,
        missile: false,
        reposition: flags_1 && random2 < 0.6,
        blocked_refused: false,
    }
}

/// Carrier `checkAttack` sliding/straight coin (`random < 0.6`).
pub fn carrier_slide_chance(random: f64) -> bool {
    random < 0.6
}

/// Carrier `pain` outcome: the sound, the move (if any) and the
/// `changed` stamp bundle (`holdFrame`/`manualSteering` cleared,
/// `yawSpeed` restored).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierPainPlan {
    /// Pain ignored (skill `3` or the `5s` throttle).
    pub taken: bool,
    pub sound: Option<&'static str>,
    pub move_name: Option<&'static str>,
    pub changed: bool,
}

/// Carrier `pain` host plan: skill `3` and `now < painTime` ignore
/// the hit (after the host's `damagedSkin`); else the throttle
/// stamps `painTime = now + 5` and tiers by damage — `< 10` small
/// sound only, `< 30` medium sound plus a `0.5` light move, else
/// large sound plus the heavy move. `random` is the light-move
/// draw (drawn only on the medium lane).
pub fn carrier_pain(
    skill: i32,
    now: f64,
    pain_time: f64,
    damage: f64,
    random: f64,
) -> CarrierPainPlan {
    if skill == 3 || now < pain_time {
        return CarrierPainPlan {
            taken: false,
            sound: None,
            move_name: None,
            changed: false,
        };
    }
    if damage < CARRIER_PAIN_SMALL {
        CarrierPainPlan {
            taken: true,
            sound: Some(CARRIER_PAIN_SMALL_SOUND),
            move_name: None,
            changed: false,
        }
    } else if damage < CARRIER_PAIN_MEDIUM {
        let light = random < 0.5;
        CarrierPainPlan {
            taken: true,
            sound: Some(CARRIER_PAIN_MEDIUM_SOUND),
            move_name: if light {
                Some("carrier_move_pain_light")
            } else {
                None
            },
            changed: light,
        }
    } else {
        CarrierPainPlan {
            taken: true,
            sound: Some(CARRIER_PAIN_LARGE_SOUND),
            move_name: Some("carrier_move_pain_heavy"),
            changed: true,
        }
    }
}

/// Carrier `die` outcome: the host plays the death sound, stamps
/// `dead`/`canTakeDamage`/`count = 0` and sets the death move.
pub fn carrier_die_move() -> &'static str {
    "carrier_move_death"
}

/// Carrier `coopCheck` entry gate: cooperative mode and
/// `wait <= now` (TS no-ops on `mode !== "coop" || wait > now`,
/// before scanning for behind-or-below players).
pub fn carrier_coop_ready(coop: bool, wait: f64, now: f64) -> bool {
    coop && wait <= now
}

/// Carrier `coopCheck` outcome: the host retargets to the chosen
/// player (`wait = now + 2`, enemy swap, rocket volley, restore).
/// `random` is the index draw over the eligible player list
/// (`candidates` pre-filtered by the host to the live, behind-or-below
/// with a clear trace). The host no-ops outside coop or while
/// `wait > now` (see [`carrier_coop_ready`]).
pub fn carrier_coop_choice(candidates: usize, random: f64) -> Option<usize> {
    if candidates == 0 {
        None
    } else {
        Some((random * candidates as f64).floor() as usize % candidates)
    }
}

/// Carrier `CarrierGrenade` outcome: the right/up spreads for the
/// current `time` step and the clipped aim `z` (`[-0.5, 0.15]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierGrenadePlan {
    pub right_spread: f64,
    pub up_spread: f64,
    pub direction_sign: f64,
}

/// Carrier `CarrierGrenade` spreads: `time = trunc((now - timestamp) / 0.4)`
/// over the `±1` side roll (`random < 0.5 ? -1 : 1`); the host
/// computes `aim = normalize(enemy - start) + right * r + up * u` and
/// clips `z` into `[-0.5, 0.15]` before `fireGrenade(..., 50, 600,
/// 2.5, 90, false, false, true)` with the `53` effect flash.
/// `random` is the side draw (drawn before the time step).
pub fn carrier_grenade(now: f64, timestamp: f64, random: f64) -> CarrierGrenadePlan {
    let sign = if random < 0.5 { -1.0 } else { 1.0 };
    let time = ((now - timestamp) / CARRIER_GRENADE_PERIOD).trunc() as i32;
    let (right_spread, up_spread) = match time {
        0 => (0.15 * sign, 0.1 - 0.1 * sign),
        2 => (-0.15 * sign, 0.1 + 0.1 * sign),
        1 | 3 => (0.0, 0.1),
        _ => (0.0, 0.0),
    };
    CarrierGrenadePlan {
        right_spread,
        up_spread,
        direction_sign: sign,
    }
}

/// Carrier `CarrierGrenade` clipped aim `z` (`max(-0.5, min(0.15, z))`).
pub fn carrier_grenade_clip_z(z: f64) -> f64 {
    z.clamp(-0.5, 0.15)
}

/// Carrier MG spin-down sound on exit (`m_rogue_carrier.cpp`: `weapons/chngnd1a.wav`).
pub const CARRIER_MG_STOP_SOUND: &str = "weapons/chngnd1a.wav";
/// In Rerelease `m_rogue_carrier.cpp:1135-1142`, `carrier_dead` explodes with `TE_EXPLOSION1_BIG` + gibs instead of leaving a corpse.
pub const CARRIER_DEAD_EXPLODES: bool = true;

/// Rerelease `carrier_reattack_mg` plan (`m_rogue_carrier.cpp:857-887`):
/// always fires `CarrierMachineGun`, loops on `frandom() < 0.6f` (extending
/// `melee_debounce_time` by `0.25..0.50s`) or `melee_debounce_time > now`,
/// otherwise transitions to `carrier_move_attack_post_mg` playing `weapons/chngnd1a.wav`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierReattackMgPlan {
    pub fire_mg: bool,
    pub next_move: &'static str,
    pub next_melee_debounce: f64,
    pub stop_sound: Option<&'static str>,
}

pub fn carrier_reattack_mg_rerelease(
    enemy_in_front: bool,
    now: f64,
    melee_debounce_time: f64,
    random: f64,
    extend_random: f64,
) -> CarrierReattackMgPlan {
    if enemy_in_front {
        if random < 0.6 {
            let extended = melee_debounce_time.max(now) + 0.25 + extend_random * 0.25;
            return CarrierReattackMgPlan {
                fire_mg: true,
                next_move: "carrier_move_attack_mg",
                next_melee_debounce: extended,
                stop_sound: None,
            };
        }
        if melee_debounce_time > now {
            return CarrierReattackMgPlan {
                fire_mg: true,
                next_move: "carrier_move_attack_mg",
                next_melee_debounce: melee_debounce_time,
                stop_sound: None,
            };
        }
    }
    CarrierReattackMgPlan {
        fire_mg: true,
        next_move: "carrier_move_attack_post_mg",
        next_melee_debounce: melee_debounce_time,
        stop_sound: Some(CARRIER_MG_STOP_SOUND),
    }
}

/// Carrier `carrier_reattack_mg` move (Rerelease: loops on `random < 0.6`, no branch to spawn).
pub fn carrier_reattack_mg(
    enemy_in_front: bool,
    random: f64,
    _random2: f64,
    _monster_slots: i32,
) -> &'static str {
    if enemy_in_front && random < 0.6 {
        "carrier_move_attack_mg"
    } else {
        "carrier_move_attack_post_mg"
    }
}

/// Carrier `carrier_reattack_gren` move: an enemy in front inside
/// the `1.3s` window stays on grenade, else the post-grenade move.
pub fn carrier_reattack_gren(enemy_in_front: bool, now: f64, timestamp: f64) -> &'static str {
    if enemy_in_front && timestamp + CARRIER_REATTACK_WINDOW > now {
        "carrier_move_attack_gren"
    } else {
        "carrier_move_attack_post_gren"
    }
}

/// Carrier `carrier_attack_gren` move (the host stamps
/// `timestamp = now` on entry, as with `carrier_prep_spawn`).
pub fn carrier_attack_gren_move() -> &'static str {
    "carrier_move_attack_gren"
}

/// Carrier `carrier_start_spawn` ideal yaw for `time` in `0..=2`
/// (`angleModScaled(yaw + (time - 1) * 30)`); `None` outside.
/// `yaw` is the `vectorToAnglesRule` yaw toward the enemy.
pub fn carrier_spawn_yaw(yaw: f64, time: i32) -> Option<f64> {
    if (0..=2).contains(&time) {
        let raw = yaw + (time - 1) as f64 * CARRIER_YAW_STEP;
        Some(raw - (raw / 360.0).trunc() * 360.0)
    } else {
        None
    }
}

/// Carrier `carrier_ready_spawn` alignment: the host holds the frame
/// (and delays the timestamp by `0.1`) while the body yaw is more
/// than `0.1` off the ideal yaw.
pub fn carrier_spawn_aligned(body_yaw: f64, ideal_yaw: f64) -> bool {
    (body_yaw - ideal_yaw).abs() <= CARRIER_YAW_TOLERANCE
}

/// Carrier `carrier_spawn_check` wind-down: past
/// `timestamp + 1.1` the host restores manual steering/yaw speed;
/// inside the window the hold frame is the `spawn08` index.
pub fn carrier_spawn_finished(now: f64, timestamp: f64) -> bool {
    now > timestamp + CARRIER_SPAWN_WINDOW
}

/// Carrier `carrier_prep_spawn` stamps: manual steering on,
/// timestamp to `now` and yaw speed `10`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarrierPrepSpawn {
    pub manual_steering: bool,
    pub yaw_speed: f64,
}

/// Carrier `carrier_prep_spawn` plan (the host still runs the
/// machine-gun volley on entry).
pub const CARRIER_PREP_SPAWN: CarrierPrepSpawn = CarrierPrepSpawn {
    manual_steering: true,
    yaw_speed: 10.0,
};

/// Carrier base yaw speed (definition `yawSpeed: 15`; TS restores
/// it after the spawn window and on pain `changed` stamps).
pub const CARRIER_YAW_SPEED: f64 = 15.0;
/// Carrier `carrier_spawn_check` restored stamps (TS clears manual
/// steering and restores the base yaw speed `15` past the window).
pub const CARRIER_SPAWN_RESTORE_YAW: f64 = 15.0;

/// Carrier callback table (`(name, handler)` pairs in the base-table
/// style): `carrier_run`/`carrier_dead` overrides, the boss-explosion
/// callback, the `Carrier*` weapon/spawn callbacks and the
/// `carrier_*` state-machine callbacks, with move/sound-only entries
/// kept as `move:`/`sound:` tags.
pub const CARRIER_CALLBACKS: &[(&str, &str)] = &[
    ("carrier_run", "carrier_run"),
    ("carrier_dead", "carrier_dead"),
    ("BossExplode", "boss_explode"),
    ("CarrierCoopCheck", "carrier_coop_check"),
    ("CarrierMachineGun", "carrier_machine_gun"),
    ("CarrierMachineGunHold", "carrier_machine_gun"),
    ("CarrierRocket", "carrier_rocket"),
    ("CarrierGrenade", "carrier_grenade"),
    ("CarrierSaveLoc", "carrier_save_loc"),
    ("CarrierRail", "carrier_rail"),
    ("carrier_attack_mg", "move:carrier_move_attack_mg"),
    ("carrier_reattack_mg", "carrier_reattack_mg"),
    ("carrier_attack_gren", "carrier_attack_gren"),
    ("carrier_reattack_gren", "carrier_reattack_gren"),
    ("carrier_prep_spawn", "carrier_prep_spawn"),
    ("carrier_start_spawn", "carrier_start_spawn"),
    ("carrier_ready_spawn", "carrier_ready_spawn"),
    ("carrier_spawn_check", "carrier_spawn_check"),
];

// ---------------------------------------------------------------------------
// Live `createStalkerDefinition` behavior (`stalker.ts`).
//
// HOST REMAINDER (documented, not faked): `game.host.trace`/`random`/
// `pointContents`/`weapons`/`sound`, `changeYaw`, `visible`,
// `blockedCheckJump/Platform`, `beginDeath`/`finishCorpse` and
// `setMove` stay host-bound. Every decision below is pure TS logic
// over explicit inputs; the host performs the recorded effects from
// the returned plans. `random` parameters are the host's
// `game.host.random()` draws, in TS draw order.
// ---------------------------------------------------------------------------

/// Stalker corpse bounds (`finishCorpse`).
pub const STALKER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-28.0, -28.0, -18.0], [28.0, 28.0, -4.0]);
/// Stalker shoot muzzle offset (`{ x: 24, y: 0, z: 6 }`).
pub const STALKER_MUZZLE: Vec3 = [24.0, 0.0, 6.0];
/// Stalker shoot flash (`144`).
pub const STALKER_SHOOT_FLASH: i32 = 144;
/// Stalker `fireBlaster2` payload: damage `5` (`m_rogue_stalker.cpp:475`), speed `800`, effects `8`.
pub const STALKER_SHOOT_DAMAGE: i32 = 5;
/// Stalker blaster speed.
pub const STALKER_SHOOT_SPEED: f64 = 800.0;
/// Stalker blaster effects.
pub const STALKER_SHOOT_EFFECTS: i32 = 8;
/// Stalker pounce trigger distance (`256`).
pub const STALKER_POUNCE_RANGE: f64 = 256.0;
/// Stalker pounce max length (`450`).
pub const STALKER_POUNCE_MAX: f64 = 450.0;
/// Stalker pounce yaw tolerance (`45`).
pub const STALKER_POUNCE_YAW: f64 = 45.0;
/// Stalker pounce high-arc threshold (`32`).
pub const STALKER_POUNCE_HIGH: f64 = 32.0;
/// Stalker pounce velocity sweep (`400.1` to `800`, step `200`).
pub const STALKER_POUNCE_V0: f64 = 400.1;
/// Stalker pounce velocity ceiling.
pub const STALKER_POUNCE_V1: f64 = 800.0;
/// Stalker pounce velocity step.
pub const STALKER_POUNCE_VSTEP: f64 = 200.0;
/// Stalker `jumpStraightUp` xz jitter (`random * 10 - 5`) and up
/// impulse (`400 * gravity.z`).
pub const STALKER_JUMP_JITTER: f64 = 10.0;
/// Stalker `jumpStraightUp` up impulse.
pub const STALKER_JUMP_UP: f64 = 400.0;
/// Stalker `jumpImpulse` pairs: up (`200`, `450`), down (`100`, `300`).
pub const STALKER_JUMP_UP_PULSE: (f64, f64) = (200.0, 450.0);
/// Stalker downward jump pulse.
pub const STALKER_JUMP_DOWN_PULSE: (f64, f64) = (100.0, 300.0);
/// Stalker `jump_wait_land` airborne gravity (`1.3`) and landing
/// cadence (`attackFinished = now + 0.3`).
pub const STALKER_AIR_GRAVITY: f64 = 1.3;
/// Stalker `jump_wait_land` shot throttle.
pub const STALKER_WAIT_DELAY: f64 = 0.3;
/// Stalker `swing_attack` hit offset (`{ x: 80, y: 0, z: 0 }`),
/// damage (`5 + random * 5`), range (`50`).
pub const STALKER_SWING_OFFSET: Vec3 = [80.0, 0.0, 0.0];
/// Stalker swing damage base.
pub const STALKER_SWING_DAMAGE: i32 = 5;
/// Stalker swing range.
pub const STALKER_SWING_RANGE: i32 = 50;
/// Stalker swing sound split (`attack08` index `60`).
pub const STALKER_SWING_FRAME: i32 = 60;
/// Stalker sight sound (`sight`, `sound("stalker/sight.wav", 1)`).
pub const STALKER_SIGHT_SOUND: &str = "stalker/sight.wav";
/// Stalker idle noise (`stalker_idle_noise`, `"stalker/idle.wav"`).
pub const STALKER_IDLE_SOUND: &str = "stalker/idle.wav";
/// Stalker death sound (`beginDeath`, `"stalker/death.wav"`).
pub const STALKER_DEATH_SOUND: &str = "stalker/death.wav";
/// Stalker melee sounds.
pub const STALKER_MELEE_SOUND: &str = "stalker/melee1.wav";
/// Stalker early melee sound.
pub const STALKER_MELEE_SOUND_EARLY: &str = "stalker/melee2.wav";
/// Stalker pain throttle (`painTime = now + 3`).
pub const STALKER_PAIN_DELAY: f64 = 3.0;
/// Stalker pain damage floor (`> 10`).
pub const STALKER_PAIN_DAMAGE: f64 = 10.0;
/// Stalker dodge window (`eta` in `(0.1, 5)`).
pub const STALKER_DODGE_MIN: f64 = 0.1;
/// Stalker dodge window ceiling.
pub const STALKER_DODGE_MAX: f64 = 5.0;
/// Stalker ceiling spawn (`spawnflags & 8`).
pub const STALKER_CEILING_SPAWNFLAG: i32 = 8;
/// Stalker ceiling roll (`180`, absolute on the ceiling flip).
pub const STALKER_CEILING_ROLL: f64 = 180.0;
/// Stalker blocked jump probe (`blockedCheckJump`, `256`, `68`).
pub const STALKER_BLOCKED_JUMP_RANGE: f64 = 256.0;
/// Stalker blocked jump probe height.
pub const STALKER_BLOCKED_JUMP_HEIGHT: f64 = 68.0;
/// Stalker false-death health gate (`maxHealth / 4`), skill roll
/// (`0.2 * skill`) and heal (`1` / `2` / `3` by skill).
pub const STALKER_FALSE_DEATH_FRACTION: f64 = 4.0;
/// Stalker false-death heal amounts by skill (`1`, `2`, `3`).
pub fn stalker_heal_amount(skill: i32) -> f64 {
    match skill {
        2 => 2.0,
        3 => 3.0,
        _ => 1.0,
    }
}

/// `stalkerJumpAngles`: the two ballistic solutions from `start`
/// to `end` at `velocity` (the solver deliberately uses the
/// `800` constant rather than `sv_gravity`). Returns `(f64::NAN, ..)`
/// pairs for unsolvable velocities, matching the TS `NaN` test.
pub fn stalker_jump_angles(start: Vec3, end: Vec3, velocity: f64) -> (f64, f64) {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let dz = end[2] - start[2];
    let horizontal = (dx * dx + dy * dy).sqrt();
    let vertical = dz.abs();
    let distance = (horizontal * horizontal + vertical * vertical).sqrt();
    let angle = if vertical == 0.0 {
        0.0
    } else {
        (vertical / horizontal).atan() * if dz > 0.0 { -1.0 } else { 1.0 }
    };
    let first = ((distance * 800.0 * angle.cos().powi(2)) / velocity.powi(2) - angle.sin()).asin();
    (
        (first - angle) / 2.0,
        (std::f64::consts::PI - first - angle) / 2.0,
    )
}

/// `stalkerTransitionOK` probe length from the body origin: `-384`
/// on the ceiling, else `256` when spawned by the widow, else `180`.
pub fn stalker_transition_drop(on_ceiling: bool, spawned_by_widow: bool) -> f64 {
    if on_ceiling {
        -384.0
    } else if spawned_by_widow {
        256.0
    } else {
        180.0
    }
}

/// `stalkerTransitionOK` vertical margin: `bounds.min.z - 8` on the
/// ceiling, else `bounds.max.z + 8`.
pub fn stalker_transition_margin(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    on_ceiling: bool,
) -> f64 {
    if on_ceiling {
        bounds_min[2] - 8.0
    } else {
        bounds_max[2] + 8.0
    }
}

/// `stalkerTransitionOK` corner probe starts (the `±1` outward
/// offset, then `z = endHeight` on the host probe).
pub fn stalker_transition_corners(
    origin: Vec3,
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
) -> [Vec3; 4] {
    let off = |c: f64| if c < 0.0 { c - 1.0 } else { c + 1.0 };
    [
        [
            origin[0] + off(bounds_min[0]),
            origin[1] + off(bounds_min[1]),
            origin[2],
        ],
        [
            origin[0] + off(bounds_max[0]),
            origin[1] + off(bounds_min[1]),
            origin[2],
        ],
        [
            origin[0] + off(bounds_max[0]),
            origin[1] + off(bounds_max[1]),
            origin[2],
        ],
        [
            origin[0] + off(bounds_min[0]),
            origin[1] + off(bounds_max[1]),
            origin[2],
        ],
    ]
}

/// `stalkerTransitionOK` verdict from the host's probe facts:
/// `trace_clear` covers `fraction === 1` (then the plane-normal
/// slope `< 0.9` / `> -0.9` gate in TS), `solid_world` covers
/// `solid(trace) && world(trace, context)`, `corners_ok` covers the
/// four corner probes (each solid/world with the end height within
/// `8`). HOST REMAINDER: the trace calls themselves stay host-bound;
/// the host passes the three probe results in.
pub fn stalker_transition_ok(
    trace_clear: bool,
    slope_ok: bool,
    solid_world: bool,
    corners_ok: bool,
) -> bool {
    if (trace_clear || !solid_world) && !slope_ok {
        return false;
    }
    corners_ok
}

/// `pounce` velocity sweep: the first velocity in
/// `400.1..=800` (step `200`) whose [`stalker_jump_angles`] pair is
/// not `NaN`. Returns the velocity and the pair, or `(NaN, pair)`
/// with a `NaN` velocity when none solves.
pub fn stalker_pounce_sweep(start: Vec3, target: Vec3) -> (f64, (f64, f64)) {
    let mut velocity = STALKER_POUNCE_V0;
    while velocity <= STALKER_POUNCE_V1 {
        let jump = stalker_jump_angles(start, target, velocity);
        if !jump.0.is_nan() || !jump.1.is_nan() {
            return (velocity, jump);
        }
        velocity += STALKER_POUNCE_VSTEP;
    }
    // TS keeps the last computed `[NaN, NaN]` pair and fails.
    (f64::NAN, (f64::NAN, f64::NAN))
}

/// `pounce` chosen launch angle: the low arc unless `high` (the
/// host sets `high` when the destination sits `>= 32` above the
/// body or the origin trace is blocked by non-enemy geometry).
/// `NaN` when the sweep found no launchable velocity.
pub fn stalker_pounce_chosen(jump: (f64, f64), high: bool) -> f64 {
    if !high && !jump.0.is_nan() {
        jump.0
    } else {
        jump.1
    }
}

/// `pounce` vertical launch velocity:
/// `velocity * sin(chosen) + 0.5 * FAUX_GRAVITY * 0.1` (the `gravity`
/// host getter supplies `FAUX_GRAVITY`, `800`).
pub fn stalker_pounce_z(velocity: f64, chosen: f64, gravity: f64) -> f64 {
    velocity * chosen.sin() + 0.5 * gravity * 0.1
}

/// `pounce` horizontal launch scale: `velocity * cos(chosen)` (the
/// host scales the normalized forward vector by this).
pub fn stalker_pounce_horizontal(velocity: f64, chosen: f64) -> f64 {
    velocity * chosen.cos()
}

/// `pounce` yaw gate: `|trunc(angles.y - body.angles.y)| <= 45`
/// (`delta_yaw` is `angles.y - body.angles.y`).
pub fn stalker_pounce_yaw_ok(delta_yaw: f64) -> bool {
    delta_yaw.trunc().abs() <= STALKER_POUNCE_YAW
}

/// `pounce` reach gate: `length(destination - body.origin) <= 450`.
pub fn stalker_pounce_length_ok(length: f64) -> bool {
    length <= STALKER_POUNCE_MAX
}

/// `pounce` high-arc flag: the destination sits `>= 32` above the
/// body, or the origin trace is blocked by non-enemy geometry
/// (`fraction < 1`, hit is not the enemy).
pub fn stalker_pounce_high(delta_z: f64, origin_blocked: bool) -> bool {
    delta_z >= STALKER_POUNCE_HIGH || origin_blocked
}

/// `pounce` ballistic target: the destination lifted `32` on the
/// high arc, else the destination itself.
pub fn stalker_pounce_target(destination: Vec3, high: bool) -> Vec3 {
    if high {
        [
            destination[0],
            destination[1],
            destination[2] + STALKER_POUNCE_HIGH,
        ]
    } else {
        destination
    }
}

/// `pounce` pre-check verdict from the host's probe facts:
/// `destination_blocked` covers `(pointContents(destination) & 56)
/// != 0`, `enemy_wet` covers the target water/flood check,
/// `corner_solid` covers the four local-bounds corner probes
/// (each `(pointContents & 3) != 0` in TS, without the target
/// origin added), and `yaw_ok`/`length_ok` the
/// [`stalker_pounce_yaw_ok`]/[`stalker_pounce_length_ok`] gates.
/// Pure glue: `false` for the ceiling, a missing or airborne
/// enemy, or any failing probe.
pub fn stalker_pounce_clear(
    on_ceiling: bool,
    has_enemy: bool,
    enemy_grounded: bool,
    destination_blocked: bool,
    enemy_wet: bool,
    corner_solid: bool,
    yaw_ok: bool,
    length_ok: bool,
) -> bool {
    !on_ceiling
        && has_enemy
        && enemy_grounded
        && !destination_blocked
        && !enemy_wet
        && corner_solid
        && yaw_ok
        && length_ok
}

/// `stand`: `0.25` stand, else `idle2`.
pub fn stalker_stand_move(random: f64) -> &'static str {
    if random < 0.25 {
        "stalker_move_stand"
    } else {
        "stalker_move_idle2"
    }
}

/// `run`: `standGround` keeps the stand move, else the run move.
pub fn stalker_run_move(stand_ground: bool) -> &'static str {
    if stand_ground {
        "stalker_move_stand"
    } else {
        "stalker_move_run"
    }
}

/// `idle`: `0.35` idle, else `idle2`.
pub fn stalker_idle_move(random: f64) -> &'static str {
    if random < 0.35 {
        "stalker_move_idle"
    } else {
        "stalker_move_idle2"
    }
}

/// `attack` outcome: the move plus the `attackState` the TS writes
/// (`straight` when `random > 1 - 0.5 / skill`, else `sliding` with
/// the `0.5` lefty flip). `random2` is the lefty draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerAttackPlan {
    pub move_name: &'static str,
    pub attack_state: &'static str,
    pub lefty: bool,
}

/// `attack` host plan (`m_rogue_stalker.cpp`: flat `0.5` straight/sliding chance).
pub fn stalker_attack(_skill: i32, random: f64, random2: f64, lefty: bool) -> StalkerAttackPlan {
    if random > 0.5 {
        StalkerAttackPlan {
            move_name: "stalker_move_shoot",
            attack_state: "straight",
            lefty,
        }
    } else {
        StalkerAttackPlan {
            move_name: "stalker_move_shoot",
            attack_state: "sliding",
            lefty: if random2 <= 0.5 { !lefty } else { lefty },
        }
    }
}

/// `melee`: `swing_l`/`swing_r` coin flip.
pub fn stalker_melee_move(random: f64) -> &'static str {
    if random < 0.5 {
        "stalker_move_swing_l"
    } else {
        "stalker_move_swing_r"
    }
}

/// `shoot` pre-fire decision: grounded with a `0.33` roll either
/// pounces (past `256` or a `0.5` roll) or jumps straight up.
/// `random2` is the pounce roll (drawn only when grounded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerShootDecision {
    pub pounce: bool,
    pub jump_straight_up: bool,
}

/// `shoot` pre-fire decision (the host no-ops without a live enemy;
/// the fire itself is `fireBlaster2` + flash `144` when the attack
/// trace hits world or the enemy).
pub fn stalker_shoot_decision(
    grounded: bool,
    distance: f64,
    random: f64,
    random2: f64,
) -> StalkerShootDecision {
    if grounded && random < 0.33 {
        if distance > STALKER_POUNCE_RANGE || random2 < 0.5 {
            StalkerShootDecision {
                pounce: true,
                jump_straight_up: false,
            }
        } else {
            StalkerShootDecision {
                pounce: false,
                jump_straight_up: true,
            }
        }
    } else {
        StalkerShootDecision {
            pounce: false,
            jump_straight_up: false,
        }
    }
}

/// `shoot` fire gate from the attack trace: TS fires `fireBlaster2`
/// (flash `144`) when the trace hits world (`none`/`world`/the world
/// actor) or the enemy itself.
pub fn stalker_shoot_allowed(world_hit: bool, hit_is_enemy: bool) -> bool {
    world_hit || hit_is_enemy
}

/// `shoot` lead roll (`m_rogue_stalker.cpp:466`: flat `0.3` chance).
pub fn stalker_lead(_skill: i32, random: f64) -> bool {
    random < 0.3
}

/// `shoot` led aim point (`origin + velocity * (dist / 1000)`),
/// where `dist` is the aim-vector length.
pub fn stalker_lead_end(enemy_origin: Vec3, enemy_velocity: Vec3, dist: f64) -> Vec3 {
    let t = dist / 1000.0;
    [
        enemy_origin[0] + enemy_velocity[0] * t,
        enemy_origin[1] + enemy_velocity[1] * t,
        enemy_origin[2] + enemy_velocity[2] * t,
    ]
}

/// `stalker_shoot_attack2` gate (`m_rogue_stalker.cpp:499`: flat `0.5` chance).
pub fn stalker_shoot_second(_skill: i32, random: f64) -> bool {
    random < 0.5
}

/// `swing_attack`: damage `5 + floor(random * 5)`; the sound is
/// `melee2` before the `attack08` index (`60`), else `melee1`.
/// `random` is the damage draw.
pub fn stalker_swing_damage(random: f64) -> i32 {
    STALKER_SWING_DAMAGE + (random * 5.0).floor() as i32
}

/// `swing_attack` sound by entity frame.
pub fn stalker_swing_sound(frame: i32) -> &'static str {
    if frame < STALKER_SWING_FRAME {
        STALKER_MELEE_SOUND_EARLY
    } else {
        STALKER_MELEE_SOUND
    }
}

/// `jump_straightup` xz jitter draw (`random * 10 - 5` per axis).
pub fn stalker_jump_jitter(random: f64) -> f64 {
    random * STALKER_JUMP_JITTER - 5.0
}

/// `jump_straightup` vertical impulse (`velocity.z - 400 *
/// gravityVector.z`; the host flips `gravityVector.z` to `1` on the
/// ceiling-transition lane).
pub fn stalker_jump_straightup_z(velocity_z: f64, gravity_z: f64) -> f64 {
    velocity_z - STALKER_JUMP_UP * gravity_z
}

/// `jumpStraightUp` lane plan: dead or an airborne floor body
/// no-ops; the ceiling detaches (roll `+180`) only when the
/// transition probes pass; a grounded floor body impulses and
/// flips to the ceiling roll (`180`) only when the transition
/// probes pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerJumpStraightUp {
    pub detach: bool,
    pub impulse: bool,
    pub flip: bool,
}

/// `jumpStraightUp` host plan (the host applies the jittered
/// velocity from [`stalker_jump_jitter`]/[`stalker_jump_straightup_z`]
/// and the [`stalker_detach_roll`]/`STALKER_CEILING_ROLL` stamps
/// from the lane).
pub fn stalker_jump_straightup_plan(
    dead: bool,
    on_ceiling: bool,
    transition_ok: bool,
    grounded: bool,
) -> StalkerJumpStraightUp {
    if dead {
        return StalkerJumpStraightUp {
            detach: false,
            impulse: false,
            flip: false,
        };
    }
    if on_ceiling {
        return StalkerJumpStraightUp {
            detach: transition_ok,
            impulse: false,
            flip: false,
        };
    }
    if !grounded {
        return StalkerJumpStraightUp {
            detach: false,
            impulse: false,
            flip: false,
        };
    }
    StalkerJumpStraightUp {
        detach: false,
        impulse: true,
        flip: transition_ok,
    }
}

/// `jumpImpulse` pairs: up (`200`, `450`), down (`100`, `300`).
/// The host adds `forward * forward_speed + up * up_speed` to the
/// velocity and stamps `timestamp = now`.
pub fn stalker_jump_pulse(up: bool) -> (f64, f64) {
    if up {
        STALKER_JUMP_UP_PULSE
    } else {
        STALKER_JUMP_DOWN_PULSE
    }
}

/// `jump_wait_land` gravity/frame stamps: airborne in flight the
/// gravity is `1.3` and the frame holds, resetting to `1` and
/// advancing on landing or once the jump finishes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerWaitLand {
    pub gravity: f64,
    pub advance: bool,
}

/// `jump_wait_land` stamps by lane.
pub fn stalker_jump_wait_land(airborne: bool, jump_finished: bool) -> StalkerWaitLand {
    if airborne {
        if jump_finished {
            StalkerWaitLand {
                gravity: 1.0,
                advance: true,
            }
        } else {
            StalkerWaitLand {
                gravity: STALKER_AIR_GRAVITY,
                advance: false,
            }
        }
    } else {
        StalkerWaitLand {
            gravity: 1.0,
            advance: true,
        }
    }
}

/// `jump_wait_land` mid-air shot gate (`m_rogue_stalker.cpp:779`: flat `0.4` chance).
pub fn stalker_wait_shot(_skill: i32, random: f64) -> bool {
    random < 0.4
}

/// Detach roll: `z + 180`, wrapping past `360`.
pub fn stalker_detach_roll(angles_z: f64) -> f64 {
    let roll = angles_z + 180.0;
    if roll > 360.0 {
        roll - 360.0
    } else {
        roll
    }
}

/// `initialize` ceiling spawn (`spawnflags & 8` flips
/// `gravityVector.z` to `1` and the roll to `180`).
pub fn stalker_ceiling_spawn(spawnflags: i32) -> bool {
    (spawnflags & STALKER_CEILING_SPAWNFLAG) != 0
}

/// `ceiling`: on the ceiling when `gravityVector.z > 0`.
pub fn stalker_ceiling(gravity_z: f64) -> bool {
    gravity_z > 0.0
}

/// `pain` move lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StalkerPainLane {
    /// Skill `3` / airborne / false-death moves / dead: no-op.
    Noop,
    /// `stalker_move_false_death` -> `reactivate`.
    Reactivate,
    /// Low-health feign (`standGround`, gravity `-1`, roll `0`).
    FalseDeath,
    /// Grounded `0.5` jump-straight-up, else the pain move.
    JumpOrPain,
    /// `painTime` throttle: no-op.
    Throttled,
}

/// `pain` host plan: the move lane plus the side stamps
/// (`standGround`/gravity/roll for the feign lane, the `3s`
/// throttle, the pain sound).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerPainPlan {
    pub lane: StalkerPainLane,
    pub stand_ground: bool,
    pub gravity_z: f64,
    pub roll_zero: bool,
    pub sound: Option<&'static str>,
}

/// `pain` host plan.
///
/// `dead` covers `state.dead`; `skill3` covers `skill == 3`;
/// `grounded` covers `body.ground !== null`; `move_name` is the
/// current move; `health`/`max_health` the feign gate; `random` the
/// feign roll (`0.2 * skill`); `random2` (the `0.5` jump roll) is
/// resolved by [`stalker_pain_move`] on the `JumpOrPain` lane;
/// `on_ceiling`/`transition_ok` the ceiling feign gate;
/// `now`/`pain_time` the `3s` throttle; `damage` the `> 10` floor.
/// `MOD_CHAINFIST` ordinal (`40`) that bypasses `damage > 10` and Nightmare pain suppression.
pub const STALKER_MOD_CHAINFIST: i32 = 40;

/// Rerelease `stalker_pain` (`m_rogue_stalker.cpp:393-425`) with explicit `mod_id`:
/// evaluates `Reactivate` and `FalseDeath` (flat `0.30` chance) BEFORE Nightmare `skill3`
/// suppression, and lets `MOD_CHAINFIST` bypass `damage > 10` and `skill3`.
#[allow(clippy::too_many_arguments)]
pub fn stalker_pain_with_mod(
    dead: bool,
    skill3: bool,
    grounded: bool,
    move_name: &str,
    health: f64,
    max_health: f64,
    _skill: i32,
    random: f64,
    _random2: f64,
    on_ceiling: bool,
    transition_ok: bool,
    now: f64,
    pain_time: f64,
    damage: f64,
    mod_id: i32,
) -> StalkerPainPlan {
    if dead
        || move_name == "stalker_move_false_death_end"
        || move_name == "stalker_move_false_death_start"
    {
        return StalkerPainPlan {
            lane: StalkerPainLane::Noop,
            stand_ground: false,
            gravity_z: 0.0,
            roll_zero: false,
            sound: None,
        };
    }
    if move_name == "stalker_move_false_death" {
        return StalkerPainPlan {
            lane: StalkerPainLane::Reactivate,
            stand_ground: false,
            gravity_z: 0.0,
            roll_zero: false,
            sound: None,
        };
    }
    if health > 0.0
        && health < max_health / STALKER_FALSE_DEATH_FRACTION
        && random < 0.30
        && (!on_ceiling || transition_ok)
    {
        return StalkerPainPlan {
            lane: StalkerPainLane::FalseDeath,
            stand_ground: true,
            gravity_z: -1.0,
            roll_zero: true,
            sound: None,
        };
    }
    if now < pain_time {
        return StalkerPainPlan {
            lane: StalkerPainLane::Throttled,
            stand_ground: false,
            gravity_z: 0.0,
            roll_zero: false,
            sound: None,
        };
    }
    let is_chainfist = mod_id == STALKER_MOD_CHAINFIST;
    if (is_chainfist || damage > STALKER_PAIN_DAMAGE) && (grounded || !skill3 || is_chainfist) {
        StalkerPainPlan {
            lane: if skill3 && !is_chainfist && !grounded {
                StalkerPainLane::Throttled
            } else {
                StalkerPainLane::JumpOrPain
            },
            stand_ground: false,
            gravity_z: 0.0,
            roll_zero: false,
            sound: Some("stalker/pain.wav"),
        }
    } else {
        StalkerPainPlan {
            lane: StalkerPainLane::Throttled,
            stand_ground: false,
            gravity_z: 0.0,
            roll_zero: false,
            sound: Some("stalker/pain.wav"),
        }
    }
}

/// `pain` host plan (delegates to [`stalker_pain_with_mod`] with `mod_id = 0`).
#[allow(clippy::too_many_arguments)]
pub fn stalker_pain(
    dead: bool,
    skill3: bool,
    grounded: bool,
    move_name: &str,
    health: f64,
    max_health: f64,
    skill: i32,
    random: f64,
    random2: f64,
    on_ceiling: bool,
    transition_ok: bool,
    now: f64,
    pain_time: f64,
    damage: f64,
) -> StalkerPainPlan {
    stalker_pain_with_mod(
        dead,
        skill3,
        grounded,
        move_name,
        health,
        max_health,
        skill,
        random,
        random2,
        on_ceiling,
        transition_ok,
        now,
        pain_time,
        damage,
        0,
    )
}

/// `pain` move for the [`StalkerPainLane::JumpOrPain`] lane:
/// grounded with a `0.5` roll jumps, else plays the pain move.
pub fn stalker_pain_move(grounded: bool, random: f64) -> &'static str {
    if grounded && random < 0.5 {
        "stalker_move_jump_straightup"
    } else {
        "stalker_move_pain"
    }
}

/// `stalker_heal` outcome: the host sets health, clears the feign
/// skin past half health and reactivates at full health.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StalkerHeal {
    pub health: f64,
    pub clear_skin: bool,
    pub reactivate: bool,
}

/// `stalker_heal` kernel: `hp = health + heal_amount(skill)`
/// (the host clamps to max health); skin clears when `hp >
/// maxHealth / 2`; reactivates (`false_death_end`, `standGround`
/// cleared) when `hp >= maxHealth`.
pub fn stalker_heal(skill: i32, health: f64, max_health: f64) -> StalkerHeal {
    let hp = health + stalker_heal_amount(skill);
    StalkerHeal {
        health: hp.min(max_health),
        clear_skin: hp > max_health / 2.0,
        reactivate: hp >= max_health,
    }
}

/// `reactivate`: `standGround` cleared, false-death end move.
pub fn stalker_reactivate_move() -> &'static str {
    "stalker_move_false_death_end"
}

/// `dodge` outcome: adopt the attacker and `foundTarget`, jump
/// straight up on an incoming eta inside `(0.1, 5)`, else no-op.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StalkerDodge {
    Noop,
    AdoptEnemy,
    Jump,
}

/// `dodge` host plan: airborne or dead no-ops; without an enemy the
/// host adopts the attacker; with eta inside `[0.1, 5]` it jumps
/// (TS no-ops only on `eta < 0.1 || eta > 5`); outside the window it
/// no-ops. `eta` is unused on the adopt lane.
pub fn stalker_dodge(grounded: bool, dead: bool, has_enemy: bool, eta: f64) -> StalkerDodge {
    if !grounded || dead {
        return StalkerDodge::Noop;
    }
    if !has_enemy {
        return StalkerDodge::AdoptEnemy;
    }
    if (STALKER_DODGE_MIN..=STALKER_DODGE_MAX).contains(&eta) {
        StalkerDodge::Jump
    } else {
        StalkerDodge::Noop
    }
}

/// `blocked` outcome: the detach/pounce/jump lanes, or refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StalkerBlocked {
    Refused,
    Detach,
    Pounce,
    JumpUp,
    JumpDown,
    Platform,
}

/// `blocked` host plan.
///
/// `alive_enemy` covers `aliveEnemy(context) && enemy !== null`;
/// `rerelease` picks the edition gate; `rogue_shot` covers
/// `rogueBlockedCheckShot(0.25 + 0.05 * skill, source)` (classic
/// only); `on_ceiling` + `transition_ok` drive the ceiling detach;
/// `is_visible` covers `visible(context)`; `jump_probe` covers
/// `blockedCheckJump(distance, 256, 68) != "none"`; `enemy_above`
/// picks the up/down jump move; `on_platform` covers
/// `blockedCheckPlatform(distance)`; `rerelease_roll` is the
/// `0.1` pounce roll (rerelease + visible only).
pub fn stalker_blocked(
    alive_enemy: bool,
    rerelease: bool,
    rogue_shot: bool,
    on_ceiling: bool,
    transition_ok: bool,
    visible: bool,
    jump_probe: bool,
    enemy_above: bool,
    on_platform: bool,
    rerelease_roll: bool,
) -> StalkerBlocked {
    if !alive_enemy {
        return StalkerBlocked::Refused;
    }
    if !rerelease && rogue_shot {
        return StalkerBlocked::Pounce;
    }
    if on_ceiling {
        if transition_ok {
            return StalkerBlocked::Detach;
        }
        return StalkerBlocked::Refused;
    }
    if !rerelease && visible {
        return StalkerBlocked::Pounce;
    }
    if jump_probe {
        return if enemy_above {
            StalkerBlocked::JumpUp
        } else {
            StalkerBlocked::JumpDown
        };
    }
    if on_platform {
        return StalkerBlocked::Platform;
    }
    if rerelease && visible && rerelease_roll {
        return StalkerBlocked::Pounce;
    }
    StalkerBlocked::Refused
}

/// `die` outcome: the host tosses the body, levels the roll, sets
/// gravity `-1` and runs `beginDeath` with the death sound/move.
pub fn stalker_die_move() -> &'static str {
    "stalker_move_death"
}

/// Stalker callback table (`(name, handler)` pairs in the base-table
/// style): the `stalker_*` state-machine callbacks, move/sound-only
/// entries kept as `move:`/`sound:` tags, and the engine
/// `monster_done_dodge` hook.
pub const STALKER_CALLBACKS: &[(&str, &str)] = &[
    ("stalker_stand", "stalker_stand"),
    ("stalker_walk", "move:stalker_move_walk"),
    ("stalker_run", "stalker_run"),
    ("stalker_idle_noise", "sound:stalker/idle.wav"),
    ("stalker_false_death", "move:stalker_move_false_death"),
    ("stalker_heal", "stalker_heal"),
    ("stalker_shoot_attack", "stalker_shoot_attack"),
    ("stalker_shoot_attack2", "stalker_shoot_attack2"),
    ("stalker_swing_attack", "stalker_swing_attack"),
    ("stalker_jump_straightup", "stalker_jump_straightup"),
    ("stalker_jump_wait_land", "stalker_jump_wait_land"),
    ("stalker_jump_up", "stalker_jump_up"),
    ("stalker_jump_down", "stalker_jump_down"),
    ("monster_done_dodge", "finish_dodge"),
    ("stalker_dead", "stalker_dead"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_stalker_and_widow_rerelease_parity() {
        assert_eq!(WIDOW_SCALE, 2.0);
        assert_eq!(WIDOW2_SCALE, 2.0);
        assert_eq!(CARRIER_SPAWN_WINDOW, 2.0);
        assert_eq!(carrier_monster_slots(0), 3);
        assert_eq!(carrier_monster_slots(1), 4);
        assert_eq!(carrier_monster_slots(2), 6);
        assert_eq!(carrier_monster_slots(3), 7);
        assert_eq!(carrier_spawn_child_weighted(0.5), "monster_flyer");
        assert_eq!(carrier_spawn_child_weighted(0.8), "monster_kamikaze");
        let mg = carrier_reattack_mg_rerelease(true, 10.0, 9.0, 0.2, 0.5);
        assert!(mg.fire_mg);
        assert_eq!(mg.next_move, "carrier_move_attack_mg");
        let mg_stop = carrier_reattack_mg_rerelease(false, 10.0, 9.0, 0.9, 0.0);
        assert_eq!(mg_stop.stop_sound, Some("weapons/chngnd1a.wav"));

        assert_eq!(STALKER_SHOOT_DAMAGE, 5);
        assert!(stalker_lead(0, 0.29));
        assert!(!stalker_lead(3, 0.31));
        assert!(stalker_shoot_second(0, 0.49));
        assert!(!stalker_shoot_second(3, 0.51));
        assert!(stalker_wait_shot(0, 0.39));
        assert!(!stalker_wait_shot(3, 0.41));
        // Nightmare skill3 still allows reactivate and false death before pain suppression.
        let react = stalker_pain(
            false,
            true,
            true,
            "stalker_move_false_death",
            50.0,
            250.0,
            3,
            0.5,
            0.5,
            false,
            true,
            10.0,
            0.0,
            20.0,
        );
        assert_eq!(react.lane, StalkerPainLane::Reactivate);
        let fd = stalker_pain(
            false,
            true,
            true,
            "stalker_move_run",
            40.0,
            250.0,
            0,
            0.25,
            0.5,
            false,
            true,
            10.0,
            0.0,
            5.0,
        );
        assert_eq!(fd.lane, StalkerPainLane::FalseDeath);
        let cf = stalker_pain_with_mod(
            false,
            true,
            true,
            "stalker_move_run",
            200.0,
            250.0,
            3,
            0.9,
            0.5,
            false,
            true,
            10.0,
            0.0,
            7.0,
            STALKER_MOD_CHAINFIST,
        );
        assert_eq!(cf.lane, StalkerPainLane::JumpOrPain);
    }
}
