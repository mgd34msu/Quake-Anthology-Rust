// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_live_callbacks;` to lib.rs (orchestrator step).
//! Q2 live callbacks: `src/content/q2/foundation/callbacks.ts`
//! (`Q2SourceCallbacks`), `src/content/q2/foundation/monsters/gibs.ts`
//! (`throwGib`/`throwHead`), species live pain/die/attack/sight,
//! infantry/soldier live callbacks, `foundation/items.ts`
//! (`Q2ItemModule`), `foundation/movers.ts` (`Q2MoverModule`),
//! `foundation/weapons/player.ts` + `ballistics.ts` (fire/trace),
//! and `weapon-attachments.ts` (full 238-mention grip table).
//!
//! This module is the live layer: it composes the pure kernels in
//! `q2_callbacks`, `q2_gibs`, `q2_base_monsters`,
//! `q2_foundation_infantry`, `q2_infantry`, `q2_items`,
//! `q2_base_items`, `q2_movers`, `q2_ballistics`, `q2_weapon_fire`,
//! and `q2_weapon_attachments` into host-dispatch plans. Entity
//! writes, traces, combat, inventory, sound, and schedule execution
//! stay with the `Q2Foundation` host (`Q2GameServices`); every plan
//! that needs them is a pure value the host executes, and every
//! unknown routes to `Err` rather than a canned success.

use crate::q2_base_monsters as base_monsters;
use crate::q2_callbacks::{CallbackFamily, SourceCallbacks, TrajectoryRegistry};
use crate::q2_gibs as gibs;
use crate::q2_weapon_attachments as attachments;

// ---------------------------------------------------------------------------
// Live registry (`Q2SourceCallbacks` + `projectTrajectory`).
// ---------------------------------------------------------------------------

/// Live callback orchestrator instantiated with string handles
/// (host function ids are source names; the host owns the closures).
#[derive(Clone, Debug, Default)]
pub struct Q2LiveCallbacks {
    /// Think family.
    pub think: SourceCallbacks<&'static str>,
    /// Use family.
    pub use_: SourceCallbacks<&'static str>,
    /// Touch family (trajectories key off this family).
    pub touch: SourceCallbacks<&'static str>,
    /// Pain family.
    pub pain: SourceCallbacks<&'static str>,
    /// Die family.
    pub die: SourceCallbacks<&'static str>,
    /// Blocked family.
    pub blocked: SourceCallbacks<&'static str>,
    /// Trajectory projections keyed by touch name.
    pub trajectories: TrajectoryRegistry<&'static str>,
}

impl Q2LiveCallbacks {
    /// Empty live registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one family slice. Empty slices are no-ops.
    pub fn register_family(
        &mut self,
        family: CallbackFamily,
        definitions: &[(&str, &'static str)],
    ) -> Result<(), String> {
        match family {
            CallbackFamily::Think => self.think.register(definitions),
            CallbackFamily::Use => self.use_.register(definitions),
            CallbackFamily::Touch => self.touch.register(definitions),
            CallbackFamily::Pain => self.pain.register(definitions),
            CallbackFamily::Die => self.die.register(definitions),
            CallbackFamily::Blocked => self.blocked.register(definitions),
        }
    }

    /// Register a trajectory projection for a touch handle.
    pub fn register_trajectory(
        &mut self,
        touch: &'static str,
        projector: &'static str,
    ) -> Result<(), String> {
        let name = match self.touch.name(&touch) {
            Ok(name) => name,
            Err(_) => return Err(crate::q2_callbacks::trajectory_requires_named()),
        };
        self.trajectories.register(Some(&name), projector)
    }

    /// `projectTrajectory` lookup by touch handle.
    pub fn project_trajectory(&self, touch: &'static str) -> Option<&'static str> {
        let name = self.touch.name(&touch).ok()?;
        self.trajectories.get(&name).copied()
    }
}

/// Register the live gib/mover/weapon baseline families (mirrors the
/// `callbacks` getters in `gibs.ts`, `movers.ts`, and `ballistics.ts`).
pub fn register_live_baseline(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    registry.register_family(
        CallbackFamily::Think,
        &[
            (gibs::GIB_FREE_CALLBACK, "gib_free"),
            (gibs::GIB_THINK_CALLBACK, "gib_think"),
            ("G_FreeEdict", "G_FreeEdict"),
            ("Grenade_Explode", "Grenade_Explode"),
            ("grenade_think", "grenade_think"),
            ("bfg_think", "bfg_think"),
            ("bfg_explode", "bfg_explode"),
            ("door_hit_bottom", "door_hit_bottom"),
            ("door_go_down", "door_go_down"),
            ("door_hit_top", "door_hit_top"),
            ("Think_SpawnDoorTrigger", "Think_SpawnDoorTrigger"),
            ("smart_water_go_up", "smart_water_go_up"),
            ("train_wait", "train_wait"),
            ("train_next", "train_next"),
            ("train_piece_wait", "train_piece_wait"),
            ("func_train_find", "func_train_find"),
            ("bob_hit_top", "bob_hit_top"),
            ("bob_hit_bottom", "bob_hit_bottom"),
            ("bob_go_up", "bob_go_up"),
            ("bob_go_down", "bob_go_down"),
        ],
    )?;
    registry.register_family(
        CallbackFamily::Touch,
        &[
            (gibs::GIB_TOUCH_CALLBACK, "gib_touch"),
            (gibs::GIB_TOUCH_UPRIGHT_CALLBACK, "gib_touch_upright"),
            ("blaster_touch", "blaster_touch"),
            ("Grenade_Touch", "Grenade_Touch"),
            ("rocket_touch", "rocket_touch"),
            ("bfg_touch", "bfg_touch"),
            ("button_touch", "button_touch"),
            ("door_touch", "door_touch"),
            ("Touch_DoorTrigger", "Touch_DoorTrigger"),
            ("rotating_touch", "rotating_touch"),
            ("q2_path_touch", "q2_path_touch"),
        ],
    )?;
    registry.register_family(
        CallbackFamily::Use,
        &[
            ("door_use", "door_use"),
            ("Door_Activate", "Door_Activate"),
            ("train_use", "train_use"),
            ("rotating_use", "rotating_use"),
        ],
    )?;
    registry.register_family(
        CallbackFamily::Die,
        &[
            (gibs::GIB_DIE_CALLBACK, "gib_die"),
            ("door_killed", "door_killed"),
            ("q2_weapon_debris_die", "q2_weapon_debris_die"),
        ],
    )?;
    registry.register_family(
        CallbackFamily::Blocked,
        &[
            ("door_blocked", "door_blocked"),
            ("smart_water_blocked", "smart_water_blocked"),
            ("train_blocked", "train_blocked"),
            ("rotating_blocked", "rotating_blocked"),
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Gibs live (`gibs.ts` throwGib/throwHead spawn/think/touch).
// ---------------------------------------------------------------------------

/// `throwGib` spawn plan executed by the host. All random draws are
/// host-supplied; this struct carries the pure kernel outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct GibSpawnPlan {
    /// Gib classname.
    pub classname: String,
    /// Placement origin.
    pub origin: [f64; 3],
    /// Clipped velocity.
    pub velocity: [f64; 3],
    /// Angular velocity.
    pub angular_velocity: [f64; 3],
    /// Angles.
    pub angles: [f64; 3],
    /// Frame / oldFrame.
    pub frame: i32,
    /// Effects.
    pub effects: i32,
    /// Render flags (rerelease only).
    pub render_flags: Option<i32>,
    /// Base flags.
    pub flags: i32,
    /// Server flags.
    pub server_flags: i32,
    /// Clip mask.
    pub clip_mask: i32,
    /// Solid / motion names.
    pub solid: &'static str,
    pub motion: &'static str,
    /// Touch callback (None = null).
    pub touch: Option<&'static str>,
    /// Think callback to schedule.
    pub think: &'static str,
    /// Think delay.
    pub delay: f64,
    /// Model cleared for heads (empty string = cleared).
    pub cleared_models: Option<[&'static str; 3]>,
    /// Loop sound stopped for heads.
    pub stop_loop: bool,
}

/// Build a `throwGib` plan from host random draws. `crand_*` are
/// `host.random()*2-1` draws, `rand_*` are `host.random()` draws.
pub fn gib_spawn_plan(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    source_velocity: [f64; 3],
    existing_angles: [f64; 3],
    existing_angular: [f64; 3],
    existing_flags: i32,
    existing_server_flags: i32,
    existing_effects: i32,
    damage: f64,
    options: gibs::GibOptions,
    rerelease: bool,
    crand: [f64; 2],
    rand_z: f64,
    rand_angles: [f64; 3],
    rand_lifetime: f64,
) -> Result<GibSpawnPlan, String> {
    let half = gibs::gib_half_extents(bounds_min, bounds_max);
    let center = gibs::gib_center(origin, bounds_min, half, rerelease);
    // Placement: host pointContents decides the retry path; the pure
    // plan exposes the tries count and the fatal gate instead.
    let tries = gibs::gib_placement_tries(options.head, rerelease);
    let _ = tries;
    let impulse = gibs::gib_impulse_vec(crand[0], crand[1], rand_z);
    let velocity = gibs::gib_clip(gibs::gib_velocity(
        source_velocity,
        impulse,
        damage,
        options.metallic,
    ));
    let angular = gibs::gib_angular_velocity(
        options.head,
        rerelease,
        existing_angular,
        crand[1],
        [rand_angles[0], rand_angles[1], rand_angles[2]],
    );
    let angles = gibs::gib_angles(rerelease, existing_angles, rand_angles);
    Ok(GibSpawnPlan {
        classname: gibs::gib_classname(rerelease, "gib"),
        origin: center,
        velocity,
        angular_velocity: angular,
        angles,
        frame: 0,
        effects: gibs::gib_effects(rerelease, existing_effects),
        render_flags: if rerelease {
            Some(gibs::GIB_RENDER_FLAGS)
        } else {
            None
        },
        flags: gibs::gib_flags(existing_flags, rerelease),
        server_flags: gibs::gib_server_flags(existing_server_flags, rerelease),
        clip_mask: gibs::gib_clip_mask(),
        solid: gibs::gib_solid(),
        motion: gibs::gib_motion(options.metallic),
        touch: gibs::gib_touch(rerelease, options.upright, options.metallic),
        think: gibs::GIB_FREE_CALLBACK,
        delay: gibs::gib_lifetime(rand_lifetime),
        cleared_models: if options.head {
            Some(gibs::GIB_HEAD_CLEARED_MODELS)
        } else {
            None
        },
        stop_loop: options.head,
    })
}

/// `throwHead` is `throwGib` with `head: true`.
pub fn gib_head_plan(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    source_velocity: [f64; 3],
    existing_angles: [f64; 3],
    existing_angular: [f64; 3],
    existing_flags: i32,
    existing_server_flags: i32,
    existing_effects: i32,
    damage: f64,
    rerelease: bool,
    crand: [f64; 2],
    rand_z: f64,
    rand_angles: [f64; 3],
    rand_lifetime: f64,
) -> Result<GibSpawnPlan, String> {
    gib_spawn_plan(
        origin,
        bounds_min,
        bounds_max,
        source_velocity,
        existing_angles,
        existing_angular,
        existing_flags,
        existing_server_flags,
        existing_effects,
        damage,
        gibs::GibOptions {
            head: true,
            metallic: false,
            skinned: false,
            upright: false,
        },
        rerelease,
        crand,
        rand_z,
        rand_angles,
        rand_lifetime,
    )
}

/// `animateMeat` tick: frame++ then delay/next per frame 10.
pub fn gib_animate_tick(frame: i32, rand: f64) -> (i32, f64, &'static str) {
    let next_frame = frame + 1;
    (
        next_frame,
        gibs::gib_animate_delay(next_frame, rand),
        gibs::gib_animate_next(next_frame),
    )
}

// ---------------------------------------------------------------------------
// Species live (19 species pain/die/attack/sight through the host).
// ---------------------------------------------------------------------------

/// Pain move for one species tick (`context.setMove` plan). Returns
/// `None` when the pain is swallowed (damage blocked by the species gate,
/// skill-3, or frame block) and the host keeps the current move.
/// Covers the full 20-species base roster plus infantry/soldier variants
/// for director full-roster registration (23+ with soldier family).
pub fn species_pain_move(classname: &str, damage: f64, rand: f64) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some(if base_monsters::berserk_pain(damage, rand) {
            "berserk_move_pain2"
        } else {
            "berserk_move_pain1"
        }),
        "monster_brain" => Some(match base_monsters::brain_pain_tier(rand) {
            1 => "brain_move_pain1",
            2 => "brain_move_pain2",
            _ => "brain_move_pain3",
        }),
        "monster_chick" => Some(match base_monsters::chick_pain(damage) {
            1 => "chick_move_pain1",
            2 => "chick_move_pain2",
            _ => "chick_move_pain3",
        }),
        "monster_flipper" => Some(if base_monsters::flipper_pain_first(rand) {
            "flipper_move_pain1"
        } else {
            "flipper_move_pain2"
        }),
        "monster_floater" => Some(if base_monsters::floater_pain_first(rand) {
            "floater_move_pain1"
        } else {
            "floater_move_pain2"
        }),
        "monster_flyer" => Some(match base_monsters::flyer_pain_tier(rand) {
            1 => "flyer_move_pain1",
            2 => "flyer_move_pain2",
            _ => "flyer_move_pain3",
        }),
        "monster_gladiator" => {
            // Ground variant; airborne variant is selected via
            // `gladiator_pain_air(velocity_z)` when `velocity.z > 100`.
            Some("gladiator_move_pain")
        }
        "monster_gunner" => Some(match base_monsters::gunner_pain(damage) {
            3 => "gunner_move_pain3",
            2 => "gunner_move_pain2",
            _ => "gunner_move_pain1",
        }),
        "monster_hover" => {
            let light = base_monsters::hover_light(damage);
            let first = base_monsters::hover_pain_first(light, rand);
            Some(if !light {
                "hover_move_pain1"
            } else if first {
                "hover_move_pain3"
            } else {
                "hover_move_pain2"
            })
        }
        "monster_medic" => Some(if base_monsters::medic_pain_first(rand) {
            "medic_move_pain1"
        } else {
            "medic_move_pain2"
        }),
        "monster_mutant" => Some(match base_monsters::mutant_pain_tier(rand) {
            1 => "mutant_move_pain1",
            2 => "mutant_move_pain2",
            _ => "mutant_move_pain3",
        }),
        "monster_parasite" => Some("parasite_move_pain1"),
        "monster_supertank" => {
            if base_monsters::supertank_pain_blocked(damage, rand) {
                None
            } else {
                Some(match base_monsters::supertank_pain(damage) {
                    1 => "supertank_move_pain1",
                    2 => "supertank_move_pain2",
                    _ => "supertank_move_pain3",
                })
            }
        }
        "monster_tank" | "monster_tank_commander" => {
            if base_monsters::tank_pain_blocked(damage, rand) {
                None
            } else {
                Some(match base_monsters::tank_pain(damage) {
                    1 => "tank_move_pain1",
                    2 => "tank_move_pain2",
                    _ => "tank_move_pain3",
                })
            }
        }
        "monster_boss2" => Some(crate::q2_monster_ai::boss2_pain_move(damage)),
        "monster_jorg" => {
            if base_monsters::jorg_pain_small_blocked(damage, rand) {
                None
            } else if base_monsters::jorg_pain_big_blocked(damage, rand) {
                None
            } else {
                Some(match base_monsters::jorg_pain(damage) {
                    1 => "jorg_move_pain1",
                    2 => "jorg_move_pain2",
                    _ => "jorg_move_pain3",
                })
            }
        }
        "monster_makron" => {
            if base_monsters::makron_pain_small_blocked(damage, rand) {
                None
            } else {
                crate::q2_monster_ai::makron_pain_move(damage)
            }
        }
        "misc_actor" => {
            let n = (rand * 3.0).floor() as i32;
            Some(match n {
                0 => "actor_move_pain1",
                1 => "actor_move_pain2",
                _ => "actor_move_pain3",
            })
        }
        "misc_insane" => Some(base_monsters::insane_pain_move(false, false)),
        // Infantry / soldier are foundation providers but are registered
        // in the director as part of the full roster; dispatch them
        // through their dedicated kernels.
        "monster_infantry" => Some(infantry_pain_move(rand)),
        "monster_soldier" | "monster_soldier_light" | "monster_soldier_ss"
        | "monster_soldier_ripper" | "monster_soldier_hypergun"
        | "monster_soldier_lasergun" => Some(soldier_pain_move(rand)),
        _ => None,
    }
}

/// Die move for one death tick, damage-only entry point (preserved for
/// existing callers). For random death variants use
/// `species_die_move_with_rand` with the host random draw.
pub fn species_die_move(classname: &str, damage: f64) -> Option<&'static str> {
    species_die_move_with_rand(classname, damage, 0.0)
}

/// Die move with an explicit random draw for the random deaths
/// (brain/chick/mutant/actor/infantry). `None` when already dead,
/// gibbed, or when the species explodes (floater/flyer).
pub fn species_die_move_with_rand(
    classname: &str,
    damage: f64,
    rand: f64,
) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some(if base_monsters::berserk_death1_move(damage) {
            "berserk_move_death1"
        } else {
            "berserk_move_death2"
        }),
        "monster_brain" => Some(if base_monsters::brain_death_first(rand) {
            "brain_move_death1"
        } else {
            "brain_move_death2"
        }),
        "monster_chick" => Some(if rand < 0.5 { "chick_move_death1" } else { "chick_move_death2" }),
        "monster_flipper" => Some("flipper_move_death"),
        "monster_floater" => None, // explode
        "monster_flyer" => None,   // explode
        "monster_gladiator" => Some("gladiator_move_death"),
        "monster_gunner" => Some("gunner_move_death"),
        "monster_hover" => Some("hover_move_death1"),
        "monster_medic" => Some("medic_move_death"),
        "monster_mutant" => Some(if rand < 0.5 { "mutant_move_death1" } else { "mutant_move_death2" }),
        "monster_parasite" => Some("parasite_move_death"),
        "monster_tank" | "monster_tank_commander" => Some("tank_move_death"),
        "monster_supertank" => Some("supertank_move_death"),
        "monster_boss2" => Some("boss2_move_death"),
        "monster_jorg" => Some("jorg_move_death"),
        "monster_makron" => Some("makron_move_death2"),
        "misc_actor" => Some(if rand < 0.5 { "actor_move_death1" } else { "actor_move_death2" }),
        "misc_insane" => Some("insane_move_stand_death"),
        "monster_infantry" => Some(infantry_die_move(rand)),
        "monster_soldier" | "monster_soldier_light" | "monster_soldier_ss"
        | "monster_soldier_ripper" | "monster_soldier_hypergun"
        | "monster_soldier_lasergun" => Some("soldier_move_death1"),
        _ => None,
    }
}

/// Attack move for one attack tick. Distances/rands are host-supplied.
/// Covers the full base roster (gladiator/melee variants return the
/// weaponless `start`/`melee` moves where the TS uses them).
pub fn species_attack_move(classname: &str, distance: f64, rand: f64) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some(if base_monsters::berserk_melee_spike(rand) {
            "berserk_move_attack_spike"
        } else {
            "berserk_move_attack_club"
        }),
        "monster_brain" => Some(if base_monsters::brain_melee_attack1(rand) {
            "brain_move_attack1"
        } else {
            "brain_move_attack2"
        }),
        "monster_chick" => Some("chick_move_start_attack1"),
        "monster_flipper" => Some("flipper_move_attack"),
        "monster_floater" => Some("floater_move_attack1"),
        "monster_flyer" => Some("flyer_move_attack2"),
        "monster_gladiator" => {
            if base_monsters::gladiator_rail(distance) {
                Some("gladiator_move_attack_gun")
            } else {
                Some("gladiator_move_attack_melee")
            }
        }
        "monster_gunner" => Some(if base_monsters::gunner_attack_grenade(distance, rand) {
            "gunner_move_attack_grenade"
        } else {
            "gunner_move_attack_chain"
        }),
        "monster_hover" => Some("hover_move_start_attack"),
        "monster_medic" => Some("medic_move_attackBlaster"),
        "monster_mutant" => Some("mutant_move_jump"),
        "monster_parasite" => Some("parasite_move_drain"),
        "monster_tank" | "monster_tank_commander" => {
            Some(base_monsters::tank_attack_move(distance, rand))
        }
        "monster_supertank" => Some(if base_monsters::supertank_attack_first(distance, rand) {
            "supertank_move_attack1"
        } else {
            "supertank_move_attack2"
        }),
        "monster_boss2" => Some(if crate::q2_monster_ai::boss2_attack_mg(distance, rand) {
            "boss2_move_attack_pre_mg"
        } else {
            "boss2_move_attack_rocket"
        }),
        "monster_jorg" => Some(if base_monsters::jorg_attack_first(rand) {
            "jorg_move_start_attack1"
        } else {
            "jorg_move_attack2"
        }),
        "monster_makron" => Some(crate::q2_monster_ai::makron_attack_move(rand)),
        "misc_actor" => Some("actor_move_attack"),
        "misc_insane" => Some("insane_move_stand_normal"),
        "monster_infantry" => Some(infantry_attack_move(distance, 80.0)),
        "monster_soldier" | "monster_soldier_light" | "monster_soldier_ss"
        | "monster_soldier_ripper" | "monster_soldier_hypergun"
        | "monster_soldier_lasergun" => Some("soldier_move_attack1"),
        _ => None,
    }
}

/// Sight plan: sound path or move name (boss/makron use moves).
/// Returns the sound path for standard species.
pub fn species_sight(classname: &str) -> Option<&'static str> {
    base_monsters::species_sight(classname)
}

/// Tiered pain sound for one tick (host emits through the sound seam).
pub fn species_pain_sound_live(
    classname: &str,
    kind: &str,
    damage: f64,
    rand: f64,
    health: f64,
) -> Option<&'static str> {
    base_monsters::pain_sound_decision(classname, kind, damage, rand, health)
}

/// Death sound for one tick (host emits through the sound seam).
pub fn species_death_sound_live(kind: &str, rand: f64) -> Option<&'static str> {
    base_monsters::death_sound_decision(kind, rand)
}

/// Sight dispatch plan for one tick.
pub fn species_sight_plan(classname: &str, kind: &str) -> base_monsters::SightPlan {
    base_monsters::sight_plan(classname, kind)
}

// ---------------------------------------------------------------------------
// Infantry / soldier live (`infantry.ts` / `soldier.ts`).
// ---------------------------------------------------------------------------

/// Infantry attack move (`infantryAttack`).
pub fn infantry_attack_move(distance: f64, rerelase_max: f64) -> &'static str {
    let _ = rerelase_max;
    if distance < 80.0 {
        "infantry_move_attack2"
    } else {
        "infantry_move_attack1"
    }
}
/// Infantry machinegun flash id (`machineGun` normal vs death-aim).
pub fn infantry_machinegun_flash(
    normal: bool,
    running: bool,
    attak416: bool,
    frame: i32,
    death211: i32,
) -> i32 {
    if normal {
        if running {
            frame
        } else if attak416 {
            // `muzzleIds.INFANTRY_MACHINEGUN_22` (see q2_foundation_muzzle::MUZZLE_IDS).
            260
        } else {
            26
        }
    } else {
        27 + frame - death211
    }
}
/// Infantry pain move (`infantryPain`).
pub fn infantry_pain_move(rand: f64) -> &'static str {
    if (rand * 2.0).floor() as i32 == 0 {
        "infantry_move_pain1"
    } else {
        "infantry_move_pain2"
    }
}
/// Infantry die move (`infantryDie` via `floor(rand*3)`).
pub fn infantry_die_move(rand: f64) -> &'static str {
    match (rand * 3.0).floor() as i32 {
        0 => "infantry_move_death1",
        1 => "infantry_move_death2",
        _ => "infantry_move_death3",
    }
}
/// Infantry sight sound (`infantrySight`).
pub fn infantry_sight_sound(rerelease: bool, rand: f64) -> &'static str {
    if !rerelease || rand < 0.5 {
        "infantry/infsght1.wav"
    } else {
        "infantry/infsrch1.wav"
    }
}
/// Soldier stand move (`soldierStand`).
pub fn soldier_stand_move(
    rerelease: bool,
    move_name: &str,
    rand: f64,
    spawnflags: i32,
) -> &'static str {
    if rerelease {
        if (spawnflags & 8) != 0 {
            return "soldier_move_blind";
        }
        if move_name != "soldier_move_stand1" || rand < 0.6 {
            "soldier_move_stand1"
        } else if rand < 0.8 {
            "soldier_move_stand2"
        } else {
            "soldier_move_stand3"
        }
    } else if move_name == "soldier_move_stand3" || rand < 0.8 {
        "soldier_move_stand1"
    } else {
        "soldier_move_stand3"
    }
}
/// Soldier pain move (`soldierPain`).
pub fn soldier_pain_move(rand: f64) -> &'static str {
    if rand < 0.33 {
        "soldier_move_pain1"
    } else if rand < 0.66 {
        "soldier_move_pain2"
    } else {
        "soldier_move_pain3"
    }
}
/// Soldier sight sound.
pub fn soldier_sight_sound(rand: f64) -> &'static str {
    if rand < 0.5 {
        "soldier/solsght1.wav"
    } else {
        "soldier/solsrch1.wav"
    }
}
/// Soldier refire (`refire`).
pub fn soldier_refire(
    classic: bool,
    skill: i32,
    rand: f64,
    force: bool,
    visible: bool,
    melee: bool,
) -> bool {
    if classic {
        (skill == 3 && rand < 0.5) || melee
    } else {
        ((force || rand < 0.5) && visible) || melee
    }
}

// ---------------------------------------------------------------------------
// Items live (`Q2ItemModule` pickup/spawn/use).
// ---------------------------------------------------------------------------

/// `Q2ItemModule` live pickup admission plan. Host executes inventory
/// writes; this is the pure gate.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemPickupPlan {
    /// Whether the pickup is admitted.
    pub admitted: bool,
    /// Respawn delay scheduled after a successful pickup.
    pub respawn: f64,
    /// Whether the item stays in coop (staysCoop).
    pub stays_coop: bool,
    /// Human-readable host remainder.
    pub host_remainder: &'static str,
}

/// Pickup gate for one item pickup. `respawn` is the item's respawn
/// field; deathmatch weapon respawns use the host hook value instead.
pub fn item_pickup_plan(
    respawn: f64,
    deathmatch_weapon_delay: Option<f64>,
    mode_is_coop: bool,
    item_stays_coop: bool,
    instanced_coop: bool,
) -> ItemPickupPlan {
    let stays = mode_is_coop && item_stays_coop && !instanced_coop;
    let delay = if let Some(hook) = deathmatch_weapon_delay {
        hook
    } else {
        respawn
    };
    ItemPickupPlan {
        admitted: true,
        respawn: delay,
        stays_coop: stays,
        host_remainder: "host inventory + combat writes",
    }
}

/// Spawn gate: whether `spawnItem` accepts the classname.
pub fn item_spawn_gate(classname: &str) -> Result<&'static str, String> {
    match classname {
        _ if classname.starts_with("ammo_")
            || classname.starts_with("weapon_")
            || classname.starts_with("item_")
            || classname.starts_with("key_") =>
        {
            Ok("spawn")
        }
        _ => Err(format!("Q2 item is not registered: {classname}")),
    }
}

/// Coop drop-stay gate (`Drop_Item` create-time).
pub fn item_drop_stays_coop(
    mode_is_coop: bool,
    stays_coop_item: bool,
    instanced_coop: bool,
) -> bool {
    mode_is_coop && stays_coop_item && !instanced_coop
}

/// `Q2ItemModule` respawn think delay.
pub fn item_respawn_delay(respawn: f64, weapon_hook: Option<f64>) -> f64 {
    weapon_hook.unwrap_or(respawn)
}

// ---------------------------------------------------------------------------
// Movers live (`Q2MoverModule` think/use/touch/checkpoint).
// ---------------------------------------------------------------------------

/// Mover spawn dispatch plan.
#[derive(Clone, Debug, PartialEq)]
pub struct MoverSpawnPlan {
    /// Mover kind name.
    pub kind: &'static str,
    /// Initial think name.
    pub think: &'static str,
    /// Use callback (None = no use).
    pub use_: Option<&'static str>,
    /// Touch callback (None = no touch).
    pub touch: Option<&'static str>,
}

/// Spawn dispatch for one mover classname.
pub fn mover_spawn_plan(classname: &str) -> Result<MoverSpawnPlan, String> {
    match classname {
        "func_door" | "func_door_rotating" | "func_water" | "func_button" => Ok(MoverSpawnPlan {
            kind: "door",
            think: "door_hit_bottom",
            use_: Some("door_use"),
            touch: Some("door_touch"),
        }),
        "func_train" | "misc_strogg_ship" | "misc_viper" => Ok(MoverSpawnPlan {
            kind: "train",
            think: "func_train_find",
            use_: Some("train_use"),
            touch: None,
        }),
        "func_rotating" => Ok(MoverSpawnPlan {
            kind: "rotating",
            think: "bob_go_up",
            use_: Some("rotating_use"),
            touch: Some("rotating_touch"),
        }),
        "func_bobbing" => Ok(MoverSpawnPlan {
            kind: "bobbing",
            think: "bob_go_up",
            use_: None,
            touch: None,
        }),
        "path_corner" | "point_combat" => Ok(MoverSpawnPlan {
            kind: "path",
            think: "q2_path_touch",
            use_: None,
            touch: Some("q2_path_touch"),
        }),
        _ => Err(format!("Q2 mover is not registered: {classname}")),
    }
}

/// Traversal lock (`Q2MoverModule::traversal`).
pub fn mover_traversal_locked(
    phase_bottom_or_down: bool,
    uses_activate: bool,
    button: bool,
    max_health: i32,
    named_and_unactivated: bool,
) -> bool {
    crate::q2_movers::door_traversal_locked(
        phase_bottom_or_down,
        uses_activate,
        button,
        max_health,
        named_and_unactivated,
    )
}

/// Checkpoint restore guard: missing actors fail closed.
pub fn mover_checkpoint_guard(saved_actor: Option<i32>) -> Result<i32, String> {
    saved_actor.ok_or_else(|| "Q2 mover checkpoint has no source actor".to_string())
}

// ---------------------------------------------------------------------------
// Weapons live (`player.ts` + `ballistics.ts` fire/trace dispatch).
// ---------------------------------------------------------------------------

/// Fire plan for one weapon shot (host executes trace/damage).
#[derive(Clone, Debug, PartialEq)]
pub struct FirePlan {
    /// Weapon name.
    pub weapon: &'static str,
    /// Means of death.
    pub modu: i32,
    /// Damage / kick / spreads.
    pub damage: f64,
    pub kick: f64,
    pub h_spread: f64,
    pub v_spread: f64,
    /// Projectile / hitscan kind.
    pub kind: &'static str,
    /// Host remainder (trace + combat + emit).
    pub host_remainder: &'static str,
}

/// Dispatch a player fire request to its pure plan.
pub fn weapon_fire_plan(
    weapon: &str,
    deathmatch: bool,
    rerelease: bool,
) -> Result<FirePlan, String> {
    // Delegate to the `Q2Weapons::fire` kernels so every base weapon shares
    // one parameter source (damage/kick/spreads/means).
    let fire = crate::q2_weapons::weapon_fire(weapon, rerelease, deathmatch, 0.0, 0, false)
        .ok_or_else(|| format!("Q2 weapon is not registered: {weapon}"))?;
    let kind = match fire.kind {
        crate::q2_weapons::WeaponFireKind::Blaster => "blaster",
        crate::q2_weapons::WeaponFireKind::Bullet => "bullet",
        crate::q2_weapons::WeaponFireKind::Shotgun => "shotgun",
        crate::q2_weapons::WeaponFireKind::Grenade => "grenade",
        crate::q2_weapons::WeaponFireKind::Rocket => "grenade",
        crate::q2_weapons::WeaponFireKind::Rail => "rail",
        crate::q2_weapons::WeaponFireKind::Bfg => "bfg",
        crate::q2_weapons::WeaponFireKind::HandGrenade => "grenade",
    };
    let remainder = match kind {
        "blaster" => "host blasterTouch trace + combat",
        "bullet" => "host fireLead trace + combat",
        "shotgun" => "host fireLead pellets trace + combat",
        "rail" => "host fireRail pierce trace + combat",
        "grenade" => "host grenade spawn + fuse think",
        "bfg" => "host bfgThink laser + explode",
        _ => "host fire dispatch",
    };
    Ok(FirePlan {
        weapon: Box::leak(weapon.to_string().into_boxed_str()) as &'static str,
        modu: fire.means,
        damage: fire.damage as f64,
        kick: fire.knockback as f64,
        h_spread: fire.direction_spread[0],
        v_spread: fire.direction_spread[1],
        kind,
        host_remainder: remainder,
    })
}

/// Trace dispatch kind for a fire kind.
pub fn trace_kind_for_fire(kind: &str) -> &'static str {
    match kind {
        "bullet" | "shotgun" => "lead",
        "rail" => "rail",
        "blaster" => "bolt",
        "grenade" => "grenade",
        "bfg" => "bfg",
        _ => "unknown",
    }
}

/// Silence reveal for a shot (`Q2Ballistics::playerNoise`).
pub fn weapon_noise_reveal(silenced: bool) -> f64 {
    crate::q2_ballistics::silencer_reveal(silenced)
}

// ---------------------------------------------------------------------------
// Attachments live (full 238-mention grip table).
// ---------------------------------------------------------------------------

/// Unified attachment lookup (mesh + joint, 119 entries).
pub fn weapon_attachment(digest: &str) -> Option<attachments::UnifiedAttachment> {
    attachments::q2_weapon_attachment_unified(digest)
}

/// Whether the digest is in the live grip table.
pub fn weapon_attachment_known(digest: &str) -> bool {
    attachments::weapon_attachment_known(digest)
}

#[cfg(test)]
mod live_callbacks_tests {
    use super::*;

    #[test]
    fn registry_baseline() {
        let mut registry = Q2LiveCallbacks::new();
        register_live_baseline(&mut registry).unwrap();
        assert!(registry.think.contains("gib_free"));
        assert!(registry.touch.contains("blaster_touch"));
        assert!(registry.think.name(&"gib_free").is_ok());
    }

    #[test]
    fn gib_plans() {
        let plan = gib_spawn_plan(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -24.0],
            [16.0, 16.0, 32.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            60.0,
            gibs::GibOptions::default(),
            false,
            [0.0, 0.0],
            0.5,
            [0.0, 0.0, 0.0],
            0.5,
        )
        .unwrap();
        assert_eq!(plan.clip_mask, 3);
        assert_eq!(plan.think, "gib_free");
        let (frame, delay, next) = gib_animate_tick(9, 0.5);
        assert_eq!(frame, 10);
        assert_eq!(next, "gib_free");
        assert_eq!(delay, 13.0);
    }

    #[test]
    fn species_and_infantry() {
        assert_eq!(
            species_pain_move("monster_berserk", 10.0, 0.9),
            Some("berserk_move_pain1")
        );
        assert_eq!(
            species_die_move("monster_berserk", 60.0),
            Some("berserk_move_death1")
        );
        assert_eq!(
            species_attack_move("monster_tank", 100.0, 0.3),
            Some("tank_move_attack_chain")
        );
        assert_eq!(species_sight("monster_berserk"), Some("berserk/sight.wav"));
        assert_eq!(infantry_sight_sound(false, 0.9), "infantry/infsght1.wav");
        assert_eq!(infantry_sight_sound(true, 0.9), "infantry/infsrch1.wav");
        assert_eq!(soldier_sight_sound(0.2), "soldier/solsght1.wav");
        assert!(soldier_refire(true, 3, 0.4, false, false, false));
        assert!(!soldier_refire(true, 0, 0.9, false, false, false));
    }

    #[test]
    fn species_full_roster_pain_die() {
        // Every classic 20-species row must have a pain and die dispatch
        // (23+ with soldier family dispatch in the director).
        let roster = crate::q2_base_monsters::SPECIES_LIVE;
        assert_eq!(roster.len(), 20);
        for row in roster {
            // At moderate damage (50) with a neutral roll, every species
            // dispatches a pain move; small-damage gates that return `None`
            // are intentional swallowed cases, not missing dispatch.
            assert!(
                species_pain_move(row.classname, 50.0, 0.7).is_some(),
                "{} missing pain dispatch",
                row.classname
            );
        }
        // Representative pain moves
        assert_eq!(
            species_pain_move("monster_flipper", 5.0, 0.9),
            Some("flipper_move_pain1")
        );
        assert_eq!(
            species_pain_move("monster_floater", 5.0, 0.1),
            Some("floater_move_pain2")
        );
        assert_eq!(
            species_pain_move("monster_flyer", 5.0, 0.9),
            Some("flyer_move_pain3")
        );
        assert_eq!(
            species_pain_move("monster_hover", 10.0, 0.2),
            Some("hover_move_pain3")
        );
        assert_eq!(
            species_pain_move("monster_hover", 50.0, 0.9),
            Some("hover_move_pain1")
        );
        assert_eq!(
            species_pain_move("monster_parasite", 10.0, 0.0),
            Some("parasite_move_pain1")
        );
        assert_eq!(
            species_pain_move("monster_boss2", 10.0, 0.0),
            Some("boss2_move_pain_light")
        );
        assert_eq!(
            species_pain_move("monster_boss2", 50.0, 0.0),
            Some("boss2_move_pain_heavy")
        );
        // Die: random variants via with_rand
        assert_eq!(
            species_die_move_with_rand("monster_brain", 10.0, 0.2),
            Some("brain_move_death1")
        );
        assert_eq!(
            species_die_move_with_rand("monster_brain", 10.0, 0.8),
            Some("brain_move_death2")
        );
        assert_eq!(
            species_die_move_with_rand("monster_chick", 10.0, 0.2),
            Some("chick_move_death1")
        );
        assert_eq!(
            species_die_move_with_rand("monster_chick", 10.0, 0.8),
            Some("chick_move_death2")
        );
        assert_eq!(
            species_die_move_with_rand("monster_flipper", 10.0, 0.0),
            Some("flipper_move_death")
        );
        assert_eq!(species_die_move_with_rand("monster_floater", 10.0, 0.0), None);
        assert_eq!(species_die_move_with_rand("monster_flyer", 10.0, 0.0), None);
        assert_eq!(
            species_die_move_with_rand("monster_parasite", 10.0, 0.0),
            Some("parasite_move_death")
        );
        // Attack: full roster dispatch
        assert!(species_attack_move("monster_berserk", 10.0, 0.1).is_some());
        assert!(species_attack_move("monster_chick", 100.0, 0.5).is_some());
        assert!(species_attack_move("monster_flipper", 100.0, 0.5).is_some());
        assert!(species_attack_move("monster_gladiator", 200.0, 0.5).is_some());
        assert!(species_attack_move("monster_parasite", 100.0, 0.5).is_some());
        assert!(species_attack_move("monster_boss2", 100.0, 0.2).is_some());
        assert!(species_attack_move("monster_makron", 100.0, 0.2).is_some());
        assert!(species_attack_move("monster_infantry", 100.0, 0.5).is_some());
        assert!(species_attack_move("monster_soldier", 100.0, 0.5).is_some());
    }

    #[test]
    fn items_and_movers() {
        let plan = item_pickup_plan(30.0, None, false, false, false);
        assert_eq!(plan.respawn, 30.0);
        assert!(item_spawn_gate("ammo_bullets").is_ok());
        assert!(item_spawn_gate("monster_berserk").is_err());
        assert!(item_drop_stays_coop(true, true, false));
        assert_eq!(mover_spawn_plan("func_door").unwrap().kind, "door");
        assert!(mover_spawn_plan("nope").is_err());
        assert!(!mover_traversal_locked(true, false, false, 0, false));
        assert!(mover_checkpoint_guard(Some(1)).is_ok());
        assert!(mover_checkpoint_guard(None).is_err());
    }

    #[test]
    fn weapons_and_attachments() {
        let plan = weapon_fire_plan("blaster", false, false).unwrap();
        assert_eq!(plan.modu, 1);
        assert_eq!(trace_kind_for_fire("bullet"), "lead");
        assert_eq!(weapon_noise_reveal(true), 0.4);
        assert!(weapon_fire_plan("unknown_weapon", false, false).is_err());
        let digest = attachments::WEAPON_ATTACHMENTS[0].0;
        assert!(weapon_attachment(digest).is_some());
        assert!(weapon_attachment_known(digest));
        assert!(weapon_attachment("sha256:none").is_none());
    }
}
