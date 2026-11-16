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
/// Initialize skin (`entity.skin = 3`).
pub const CHICK_HEAT_SKIN: i32 = 3;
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

/// `damagedSkin` stamp (`entity.skin = 1` below half health); skin 1
/// is not `> 1`, so a damaged chick-heat falls back to plain rockets.
pub const CHICK_HEAT_DAMAGED_SKIN: i32 = 1;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chick_heat() {
        assert_eq!(chick_heat_pain_move(5.0), "chick_move_pain1");
        assert_eq!(chick_heat_pain_move(15.0), "chick_move_pain2");
        assert_eq!(chick_heat_pain_move(30.0), "chick_move_pain3");
        assert_eq!(HEAT_MUZZLE_FRAME, 57);
        assert!(heat_seeking(2.0));
        assert!(!heat_seeking(1.0));
        assert_eq!(pain_sound(0.1), "chick/chkpain1.wav");
        assert_eq!(pain_sound(0.5), "chick/chkpain2.wav");
        assert_eq!(pain_sound(0.9), "chick/chkpain3.wav");
    }
}
