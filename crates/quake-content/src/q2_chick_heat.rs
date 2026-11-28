// SPDX-License-Identifier: GPL-2.0-or-later
//! Chick heat variant.
//! Port of `src/content/q2/missionpacks/monsters/chick-heat.ts`
//! (`createChickHeatDefinition`): skin select and pain moves, the
//! full live `pain` / `ChickRocket` drivers, and the inherited
//! `chickDefinition` spec.

/// `createChickHeatDefinition` pain leg.
pub fn chick_heat_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "chick_move_pain1"
    } else if damage <= 25.0 {
        "chick_move_pain2"
    } else {
        "chick_move_pain3"
    }
}

/// Heat rocket muzzle frame.
pub const HEAT_MUZZLE_FRAME: i64 = 57;

/// Heat rocket fire gate: skin above 1 uses heat-seeking.
pub fn heat_seeking(skin: f64) -> bool {
    skin > 1.0
}

/// Pain sound selection.
pub fn pain_sound(random: f64) -> &'static str {
    if random < 0.33 {
        "chick/chkpain1.wav"
    } else if random < 0.66 {
        "chick/chkpain2.wav"
    } else {
        "chick/chkpain3.wav"
    }
}

// ---------------------------------------------------------------------------
// Full `chick-heat.ts` fire/initialize behavior (pure kernels).
// HOST REMAINDER (documented, not faked): the host supplies the
// enemy body/eye/velocity and the `projectFlash` start (edition
// `muzzleOffset(57)`), executes the `fireHeatRocket` /
// `fireRocket` spawns, emits the `muzzle` flash, and stamps
// skin/`painTime`; the `shot` aim math, fire/muzzle branching and
// pain ordering are real TS logic below.
// ---------------------------------------------------------------------------

/// Classname of the heat variant.
pub const CHICK_HEAT_CLASSNAME: &str = "monster_chick_heat";
/// Initialize skin (`entity.skin = 2` undamaged beta skin; `| 1` -> 3 when damaged).
pub const CHICK_HEAT_SKIN: i32 = 2;
/// Pain window (`painTime + 3`).
pub const CHICK_HEAT_PAIN_WINDOW: f64 = 3.0;
/// Rocket fire parameters (`50, 500, 70, 50`).
pub const CHICK_HEAT_DAMAGE: f64 = 50.0;
pub const CHICK_HEAT_SPEED: f64 = 500.0;
pub const CHICK_HEAT_RADIUS: f64 = 70.0;
pub const CHICK_HEAT_RADIUS_DAMAGE: f64 = 50.0;
/// Pain thresholds for the move leg (10 / 25).
pub const CHICK_HEAT_PAIN_LIGHT: f64 = 10.0;
pub const CHICK_HEAT_PAIN_HEAVY: f64 = 25.0;

/// Rocket weapon selected by skin (`skin > 1` heat-seeking).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChickHeatWeapon {
    HeatRocket,
    Rocket,
}

/// `ChickRocket` weapon choice.
pub fn chick_heat_weapon(skin: f64) -> ChickHeatWeapon {
    if heat_seeking(skin) {
        ChickHeatWeapon::HeatRocket
    } else {
        ChickHeatWeapon::Rocket
    }
}

/// Initialize outcome: the skin the host stamps.
pub fn chick_heat_initialize_skin() -> i32 {
    CHICK_HEAT_SKIN
}

/// `pain`: taken when the window has expired (`now >= painTime`).
pub fn chick_heat_pain_taken(now: f64, pain_time: f64) -> bool {
    now >= pain_time
}

/// `pain`: next `painTime` stamp.
pub fn chick_heat_pain_next(now: f64) -> f64 {
    now + CHICK_HEAT_PAIN_WINDOW
}

/// `pain` sound band index (`r < 0.33 / < 0.66 / else`).
pub fn chick_heat_pain_band(random: f64) -> u8 {
    if random < 0.33 {
        0
    } else if random < 0.66 {
        1
    } else {
        2
    }
}

// ---------------------------------------------------------------------------
// Inherited `chickDefinition` spec (`{ ...chickDefinition, ... }`):
// only `classname`, `initialize`, `pain` and the `ChickRocket`
// callback are overridden; every other field and callback below is
// the base chick's, named here so the host wires the same species.
// The base handlers/moves themselves live with the base chick port.
// ---------------------------------------------------------------------------

/// Base definition spread into the heat variant.
pub const CHICK_HEAT_BASE_CLASSNAME: &str = "monster_chick";

/// Inherited chick constants (`kind`/`model`/`health`/`gibHealth`/
/// `mass`/`scale`/`initialMove` from `chickDefinition`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatSpec {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub mass: i32,
    pub scale: f64,
    pub initial_move: &'static str,
}

pub const CHICK_HEAT_SPEC: ChickHeatSpec = ChickHeatSpec {
    classname: CHICK_HEAT_CLASSNAME,
    kind: "chick",
    model: "models/monsters/bitch/tris.md2",
    health: 175,
    gib_health: -70,
    mass: 200,
    scale: 1.0,
    initial_move: "chick_move_stand",
};

/// Inherited chick bounds.
pub const CHICK_HEAT_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, 0.0], [16.0, 16.0, 56.0]);

/// Inherited handler moves/sound (`stand`/`walk`/`attack`/`melee`/
/// `sight` from `chickDefinition`; `run` is state-dependent and
/// stays with the base chick port).
pub const CHICK_HEAT_STAND_MOVE: &str = "chick_move_stand";
pub const CHICK_HEAT_WALK_MOVE: &str = "chick_move_walk";
pub const CHICK_HEAT_ATTACK_MOVE: &str = "chick_move_start_attack1";
pub const CHICK_HEAT_MELEE_MOVE: &str = "chick_move_start_slash";
pub const CHICK_HEAT_SIGHT_SOUND: &str = "chick/chksght1.wav";

/// The one callback the heat variant overrides.
pub const CHICK_HEAT_ROCKET_CALLBACK: &str = "ChickRocket";

/// Callback table (`{ ...chickDefinition.callbacks, ChickRocket }`):
/// every base chick callback name, with `ChickRocket` overridden
/// by [`chick_heat_rocket`].
pub const CHICK_HEAT_CALLBACKS: &[&str] = &[
    "chick_stand",
    "chick_run",
    "chick_dead",
    "ChickMoan",
    "chick_fidget",
    "chick_duck_down",
    "chick_duck_hold",
    "chick_duck_up",
    "Chick_PreAttack1",
    "ChickReload",
    CHICK_HEAT_ROCKET_CALLBACK,
    "ChickSlash",
    "chick_attack1",
    "chick_slash",
    "chick_rerocket",
    "chick_reslash",
];

// ---------------------------------------------------------------------------
// Live `pain` driver: `damagedSkin` runs first and unconditionally,
// then the `painTime` gate, the sound (channel 2) and the move.
// Unlike base `chickDefinition.pain` there is no `skill === 3`
// suppression: a taken pain always enters its move.
// ---------------------------------------------------------------------------

/// `damagedSkin` stamp (`entity.skin |= 1` -> skin 3 below half health,
/// preserving bit 1 so damaged chick-heat keeps firing homing rockets).
pub const CHICK_HEAT_DAMAGED_SKIN: i32 = 3;

/// `pain` sound channel (`game.sound(entity, path, 2)`).
pub const CHICK_HEAT_PAIN_CHANNEL: i32 = 2;

/// `damagedSkin`: skin 1 below half max health (host keeps the
/// current skin on `None`).
pub fn chick_heat_damaged_skin(health: f64, max_health: f64) -> Option<i32> {
    if health < max_health / 2.0 {
        Some(CHICK_HEAT_DAMAGED_SKIN)
    } else {
        None
    }
}

/// `pain` outcome: the `damagedSkin` stamp (always evaluated, even
/// when the pain is suppressed), plus the new `painTime`, sound and
/// move when the pain is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatPain {
    pub skin: Option<i32>,
    pub pain_time: Option<f64>,
    pub sound: Option<&'static str>,
    pub channel: i32,
    pub move_name: Option<&'static str>,
}

/// Port of `pain`. The host draws `random` only once the gate
/// passes (TS draws it after the early return); `damage` is
/// `reaction.damage`.
pub fn chick_heat_pain(
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    random: f64,
    damage: f64,
) -> ChickHeatPain {
    let skin = chick_heat_damaged_skin(health, max_health);
    if !chick_heat_pain_taken(now, pain_time) {
        return ChickHeatPain {
            skin,
            pain_time: None,
            sound: None,
            channel: CHICK_HEAT_PAIN_CHANNEL,
            move_name: None,
        };
    }
    ChickHeatPain {
        skin,
        pain_time: Some(chick_heat_pain_next(now)),
        sound: Some(pain_sound(random)),
        channel: CHICK_HEAT_PAIN_CHANNEL,
        move_name: Some(chick_heat_pain_move(damage)),
    }
}

// ---------------------------------------------------------------------------
// Live `ChickRocket` driver: `shot(57)` aim, the skin-selected
// rocket fire, then `muzzle(57)`. A null aim fires nothing and
// emits no muzzle flash.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// `shot(context, 57)` lead (the `lead = 0` default).
pub const CHICK_HEAT_SHOT_LEAD: f64 = 0.0;

/// One `shot` aim (`{ start, direction }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatAim {
    pub start: Vec3,
    pub direction: Vec3,
}

/// Port of `shot` aim math: `None` when the enemy body or eye is
/// missing, else `direction = normalize(eye + velocity * lead -
/// start)` (hypot normalization; a zero delta stays zero). `start`
/// is the host's `projectFlash(muzzleOffset(edition, 57))`.
pub fn chick_heat_shot(
    has_enemy_body: bool,
    eye: Option<Vec3>,
    enemy_velocity: Vec3,
    start: Vec3,
    lead: f64,
) -> Option<ChickHeatAim> {
    let eye = eye?;
    if !has_enemy_body {
        return None;
    }
    let delta = [
        eye[0] + enemy_velocity[0] * lead - start[0],
        eye[1] + enemy_velocity[1] * lead - start[1],
        eye[2] + enemy_velocity[2] * lead - start[2],
    ];
    let magnitude = delta[0].hypot(delta[1]).hypot(delta[2]);
    let direction = if magnitude == 0.0 {
        delta
    } else {
        let inv = 1.0 / magnitude;
        [delta[0] * inv, delta[1] * inv, delta[2] * inv]
    };
    Some(ChickHeatAim { start, direction })
}

/// One rocket fire (host calls `fireHeatRocket` or `fireRocket`
/// per `weapon`, with `50, 500, 70, 50` and no `turnFraction`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatRocketFire {
    pub weapon: ChickHeatWeapon,
    pub start: Vec3,
    pub direction: Vec3,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
}

/// Muzzle flash emit (`{ kind: "monster-muzzleflash", flash: 57,
/// origin: start, direction }`; the host supplies its actor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatMuzzle {
    pub kind: &'static str,
    pub flash: i64,
    pub origin: Vec3,
    pub direction: Vec3,
}

/// `ChickRocket` outcome: the fire, then the muzzle emit. Both are
/// `None` on a null aim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChickHeatRocketOutcome {
    pub fire: Option<ChickHeatRocketFire>,
    pub muzzle: Option<ChickHeatMuzzle>,
}

/// Port of the `ChickRocket` callback: `skin` is the live
/// `entity.skin` at fire time (3 from `initialize`, possibly 1
/// after `damagedSkin`), `aim` the [`chick_heat_shot`] result.
pub fn chick_heat_rocket(skin: f64, aim: Option<ChickHeatAim>) -> ChickHeatRocketOutcome {
    let Some(aim) = aim else {
        return ChickHeatRocketOutcome {
            fire: None,
            muzzle: None,
        };
    };
    ChickHeatRocketOutcome {
        fire: Some(ChickHeatRocketFire {
            weapon: chick_heat_weapon(skin),
            start: aim.start,
            direction: aim.direction,
            damage: CHICK_HEAT_DAMAGE,
            speed: CHICK_HEAT_SPEED,
            radius: CHICK_HEAT_RADIUS,
            radius_damage: CHICK_HEAT_RADIUS_DAMAGE,
        }),
        muzzle: Some(ChickHeatMuzzle {
            kind: "monster-muzzleflash",
            flash: HEAT_MUZZLE_FRAME,
            origin: aim.start,
            direction: aim.direction,
        }),
    }
}

// ---------------------------------------------------------------------------
// Live definition / registration / spawn / dispatch layer (host-loop entry
// points). Mirrors the sibling registration shapes (`q2_species_live`
// definition rows, `q2_base_monster_live` `live_registrations` /
// `register_base_monsters` / `execute_*`, `q2_missionpack_live_ai`
// `register_missionpack_ai` / `execute_action`): `chick_heat_definition`
// assembles `createChickHeatDefinition`, the register fns wire it into the
// director / foundation, and the `execute_*` fns run the TS `initialize` /
// `pain` / `ChickRocket` bodies against the director + host seams. The
// inherited `chickDefinition` think/die handlers stay with the base live
// layer by kind "chick" (`execute_die` delegates to it).
// ---------------------------------------------------------------------------

/// Shot-kind record for the heat leg (`fireHeatRocket` fire call).
pub const CHICK_HEAT_SHOT_KIND_HEAT_ROCKET: &str = "heat_rocket";
/// Shot-kind record for the plain leg (`fireRocket` fire call).
pub const CHICK_HEAT_SHOT_KIND_ROCKET: &str = "rocket";

/// Assemble `createChickHeatDefinition` (`{ ...chickDefinition, ... }`):
/// the inherited chick row with the `monster_chick_heat` classname. The
/// `initialize` skin (3) is stamped by [`execute_initialize`], not carried
/// in the row (the sibling definition rows all register `skin: 0`).
pub fn chick_heat_definition() -> crate::q2_foundation::Q2MonsterDefinition {
    crate::q2_foundation::Q2MonsterDefinition {
        classname: CHICK_HEAT_SPEC.classname,
        kind: CHICK_HEAT_SPEC.kind,
        model: CHICK_HEAT_SPEC.model,
        health: CHICK_HEAT_SPEC.health as f64,
        gib_health: CHICK_HEAT_SPEC.gib_health as f64,
        mass: CHICK_HEAT_SPEC.mass as f64,
        bounds_min: CHICK_HEAT_BOUNDS.0,
        bounds_max: CHICK_HEAT_BOUNDS.1,
        scale: CHICK_HEAT_SPEC.scale,
        initial_move: CHICK_HEAT_SPEC.initial_move,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("xatrix"),
    }
}

/// Executable registration rows: `(classname, kind, initial_move)` (mirror
/// of `live_registrations` in the sibling live layers).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![(
        CHICK_HEAT_CLASSNAME,
        CHICK_HEAT_SPEC.kind,
        CHICK_HEAT_SPEC.initial_move,
    )]
}

/// Whether `classname` is the chick-heat species (mirror of
/// `is_live_species` in the base live layer).
pub fn is_live_species(classname: &str) -> bool {
    classname == CHICK_HEAT_CLASSNAME
}

/// Register the chick-heat definition into a director (duplicate-safe:
/// already-registered classnames are skipped, mirroring
/// `register_base_monsters`). Returns the registered classnames. Register
/// before [`spawn_chick_heat`]: the director's missionpack fallback does
/// not resolve `monster_chick_heat`.
pub fn register_chick_heat(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
) -> Result<Vec<String>, String> {
    let _ = director.register(chick_heat_definition());
    Ok(vec![CHICK_HEAT_CLASSNAME.to_string()])
}

/// Register the chick-heat classname into a `Q2Foundation` (mirror of
/// `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_chick_heat_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Think callback names for the host scheduler (`CHICK_HEAT_CALLBACKS`).
pub fn think_callbacks() -> Vec<&'static str> {
    CHICK_HEAT_CALLBACKS.to_vec()
}

/// Touch callbacks: chick-heat defines none.
pub fn touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// `initialize` body (`entity.skin = 3`): the host-side skin stamp the
/// `ChickRocket` heat/plain selection reads back.
pub fn execute_initialize(actor: u32, host: &mut dyn crate::q2_monster_director::Q2MonsterHost) {
    host.set_skin(actor, CHICK_HEAT_SKIN);
}

/// Spawn + `initialize` (register first via [`register_chick_heat`]).
/// The skin (3) is stamped only when the director admits the monster.
pub fn spawn_chick_heat(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
    actor: u32,
    origin: [f64; 3],
    spawnflags: i32,
) -> Result<crate::q2_monster_director::SpawnOutcome, String> {
    let outcome = director.spawn(host, actor, CHICK_HEAT_CLASSNAME, origin, spawnflags, false)?;
    if matches!(outcome, crate::q2_monster_director::SpawnOutcome::Live(_)) {
        execute_initialize(actor, host);
    }
    Ok(outcome)
}

/// `pain` body: `damagedSkin` first and unconditionally, then the
/// `painTime` gate, one `host.random()` draw only once the gate passes
/// (TS draws it after the early return), the channel-2 sound and the
/// damage-banded move. No `skill === 3` suppression (unlike base
/// `chickDefinition.pain`): a taken pain always enters its move.
/// Returns the entered move, `None` when suppressed (skin only).
pub fn execute_pain(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (host.health(actor), m.max_health, m.pain_time, host.now())
    };
    if let Some(skin) = chick_heat_damaged_skin(health, max_health) {
        host.set_skin(actor, skin);
    }
    if !chick_heat_pain_taken(now, pain_time) {
        return None;
    }
    let random = host.random();
    let outcome = chick_heat_pain(health, max_health, now, pain_time, random, damage);
    if let Some(stamp) = outcome.pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = stamp;
        }
    }
    if let Some(sound) = outcome.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(move_name) = outcome.move_name {
        director.set_move(actor, move_name);
        Some(move_name)
    } else {
        None
    }
}

/// `die` body: inherited from `chickDefinition` (the heat variant
/// overrides only `pain` and `ChickRocket`); the base live layer
/// executes it by kind "chick".
pub fn execute_die(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
) -> Option<&'static str> {
    if director.get(actor).map(|m| m.classname.as_str()) != Some(CHICK_HEAT_CLASSNAME) {
        return None;
    }
    crate::q2_base_monster_live::execute_die(director, actor, damage, host)
}

/// Enemy eye (`enemyEye`): player view height else 22.0.
fn chick_heat_eye(host: &dyn crate::q2_monster_director::Q2MonsterHost, enemy: u32) -> Vec3 {
    let o = host.origin(enemy);
    [
        o[0],
        o[1],
        o[2] + if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        },
    ]
}

/// `ChickRocket` body: `shot(57)` aim, the skin-selected rocket fire
/// (`fireHeatRocket` when `skin > 1`, else `fireRocket`, with
/// `50, 500, 70, 50` and no `turnFraction`), then `muzzle(57)`. A null
/// aim (no enemy) fires nothing and emits no muzzle flash. `skin` is the
/// live `entity.skin` at fire time (3 from `initialize`, possibly 1
/// after `damagedSkin`).
pub fn execute_chick_rocket(
    director: &crate::q2_monster_director::Q2MonsterDirector,
    actor: u32,
    skin: f64,
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
    ballistics: &dyn crate::q2_missionpack_state::MissionPackBallistics,
    weapons: &mut dyn crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons,
) -> ChickHeatRocketOutcome {
    let enemy = match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => e,
        None => {
            return ChickHeatRocketOutcome {
                fire: None,
                muzzle: None,
            };
        }
    };
    let origin = host.origin(actor);
    let start = match crate::q2_foundation_muzzle::muzzle_offset(
        host.edition_rerelease(),
        HEAT_MUZZLE_FRAME as usize,
    ) {
        Some(m) => {
            crate::q2_monster_director::project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2])
        }
        None => origin,
    };
    let eye = chick_heat_eye(&*host, enemy);
    let aim = chick_heat_shot(
        true,
        Some(eye),
        host.velocity(enemy),
        start,
        CHICK_HEAT_SHOT_LEAD,
    );
    let outcome = chick_heat_rocket(skin, aim);
    if let Some(fire) = outcome.fire {
        let game = crate::q2_missionpack_live_ai::exec_game(&*host);
        match fire.weapon {
            ChickHeatWeapon::HeatRocket => {
                let _ = weapons.fire_heat_rocket(
                    crate::q2_missionpack_live_ai::content_actor(actor),
                    &game,
                    fire.start,
                    fire.direction,
                    fire.damage,
                    fire.speed,
                    fire.radius,
                    fire.radius_damage,
                    crate::q2_missionpack_weapons::HEAT_ROCKET_TURN,
                );
            }
            ChickHeatWeapon::Rocket => {
                let _ = ballistics.fire_rocket(
                    crate::q2_missionpack_live_ai::content_actor(actor),
                    &game,
                    fire.start,
                    fire.direction,
                    fire.damage,
                    fire.speed,
                    fire.radius,
                    fire.radius_damage,
                );
            }
        }
    }
    if let Some(muzzle) = outcome.muzzle {
        host.emit_muzzleflash(
            actor,
            HEAT_MUZZLE_FRAME as usize,
            muzzle.origin,
            muzzle.direction,
        );
    }
    outcome
}

/// Frame-action dispatch (mirror of `execute_action` in the sibling live
/// layers): the overridden `ChickRocket` is heat-aware (via
/// [`execute_chick_rocket`], with a shot record for the host); every
/// other action is the inherited `chickDefinition` callback, already
/// executed live by the base layer.
#[allow(clippy::too_many_arguments)]
pub fn execute_action(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
    actor: u32,
    skin: f64,
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
    ballistics: &dyn crate::q2_missionpack_state::MissionPackBallistics,
    weapons: &mut dyn crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons,
    action: &str,
) -> crate::q2_base_monster_live::ActionOutcome {
    if action != CHICK_HEAT_ROCKET_CALLBACK {
        return crate::q2_base_monster_live::execute_action(director, actor, host, action);
    }
    let outcome = execute_chick_rocket(&*director, actor, skin, host, ballistics, weapons);
    let mut out = crate::q2_base_monster_live::ActionOutcome::default();
    if let Some(fire) = outcome.fire {
        out.shots.push(crate::q2_base_monster_live::ShotPlan {
            kind: match fire.weapon {
                ChickHeatWeapon::HeatRocket => CHICK_HEAT_SHOT_KIND_HEAT_ROCKET,
                ChickHeatWeapon::Rocket => CHICK_HEAT_SHOT_KIND_ROCKET,
            },
            start: fire.start,
            direction: fire.direction,
            damage: fire.damage,
            speed: fire.speed,
            effects: 0,
            radius: fire.radius,
            radius_damage: fire.radius_damage,
            kick: 0.0,
            enemy: director.get(actor).and_then(|m| m.enemy),
        });
    }
    out
}
