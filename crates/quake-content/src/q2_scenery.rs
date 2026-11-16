// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 scenery kernels. Pure core of
//! `src/content/q2/foundation/scenery.ts`.

/// Debris angular speed.
pub const DEBRIS_ANGULAR: f64 = 600.0;
/// Debris lifetime base.
pub const DEBRIS_LIFETIME: f64 = 5.0;
/// Crush trace mask.
pub const CRUSH_MASK: i32 = 0x2010003;
/// Crush damage.
pub const CRUSH_DAMAGE: i32 = 100000;
/// Wall effect bits.
pub const WALL_EFFECTS_8: i32 = 0x1000;
pub const WALL_EFFECTS_16: i32 = 0x2000;

/// Debris z velocity: 100 + 100*(2r-1).
pub fn debris_z(rand: f64) -> f64 {
    100.0 + 100.0 * (rand * 2.0 - 1.0)
}
/// Debris lifetime: 5 + 5r.
pub fn debris_lifetime(rand: f64) -> f64 {
    DEBRIS_LIFETIME + rand * 5.0
}
/// Q2 clock text by style: 0 seconds, 1 minutes:seconds,
/// else hours:minutes:seconds.
pub fn q2_clock_text(seconds: i32, style: i32) -> String {
    let sec = seconds % 60;
    if style == 0 {
        return format!("{seconds:>2}");
    }
    if style == 1 {
        return format!("{:>2}:{sec:02}", seconds / 60);
    }
    let hours = seconds / 3600;
    let minutes = (seconds - hours * 3600) / 60;
    format!("{hours:>2}:{minutes:02}:{sec:02}")
}

/// Teleporter lift z.
pub const TELEPORTER_LIFT_Z: f64 = 10.0;
/// Commander collapse: omnibus at 22, ceiling 24.
pub const COMMANDER_OMNIBUS_FRAME: i32 = 22;
pub const COMMANDER_COLLAPSE_END: i32 = 24;
/// Viper bomb default damage.
pub const VIPER_BOMB_DAMAGE: i32 = 1000;
/// Teleporter effects.
pub const TELEPORTER_EFFECTS: i32 = 0x20000;
/// Blackhole render flags and gib.
pub const BLACKHOLE_FLAGS: i32 = 32;
pub const GIB_EFFECTS: i32 = 2;
/// Viewthing animation range and delay.
pub const VIEWTHING_END: i32 = 7;
pub const VIEWTHING_DELAY: f64 = 0.5;
/// Blackhole animation end.
pub const BLACKHOLE_END: i32 = 19;
/// String frame for one message character.
pub fn string_frame(character: char) -> i32 {
    if character.is_ascii_digit() {
        character.to_digit(10).unwrap() as i32
    } else if character == '-' {
        10
    } else if character == ':' {
        11
    } else {
        12
    }
}
/// Clock reset state: (value, wait) by spawnflags; up counts from 0,
/// down counts from count.
pub fn clock_reset(spawnflags: i32, count: i32) -> (i32, i32) {
    if (spawnflags & 1) != 0 {
        (0, count)
    } else if (spawnflags & 2) != 0 {
        (count, 0)
    } else {
        (0, 0)
    }
}
/// Wall effects from spawnflags.
pub fn wall_effects(spawnflags: i32) -> i32 {
    let mut effects = 0;
    if (spawnflags & 8) != 0 {
        effects |= WALL_EFFECTS_8;
    }
    if (spawnflags & 16) != 0 {
        effects |= WALL_EFFECTS_16;
    }
    effects
}

// ---------------------------------------------------------------------------
// `throwQ2Debris` + `killQ2Box` trace loop + `createQ2SceneryModule` factory
// (`src/content/q2/foundation/scenery.ts`)
// ---------------------------------------------------------------------------

/// `throwQ2Debris` random velocity: `100 * (2r - 1)` in x/y,
/// `100 + 100 * (2r - 1)` in z.
pub fn throw_debris_random_velocity(randoms: [f64; 3]) -> [f64; 3] {
    [
        100.0 * (randoms[0] * 2.0 - 1.0),
        100.0 * (randoms[1] * 2.0 - 1.0),
        100.0 + 100.0 * (randoms[2] * 2.0 - 1.0),
    ]
}

/// `throwQ2Debris` launch velocity: body velocity plus scaled randoms.
pub fn throw_debris_velocity(body_velocity: [f64; 3], randoms: [f64; 3], speed: f64) -> [f64; 3] {
    let random = throw_debris_random_velocity(randoms);
    [
        body_velocity[0] + random[0] * speed,
        body_velocity[1] + random[1] * speed,
        body_velocity[2] + random[2] * speed,
    ]
}

/// `throwQ2Debris` angular velocity: `600 * r` per axis.
pub fn throw_debris_angular(randoms: [f64; 3]) -> [f64; 3] {
    [
        DEBRIS_ANGULAR * randoms[0],
        DEBRIS_ANGULAR * randoms[1],
        DEBRIS_ANGULAR * randoms[2],
    ]
}

/// `killQ2Box` crush trace mask (`0x2010003`) and damage.
pub const KILL_BOX_MASK: i32 = CRUSH_MASK;
/// `killQ2Box` crush damage (`100000` with mod 21, flags 32).
pub const KILL_BOX_DAMAGE: i32 = CRUSH_DAMAGE;
/// `killQ2Box` damage flags (`32`).
pub const KILL_BOX_FLAGS: i32 = 32;
/// `killQ2Box` damage mod (`21`).
pub const KILL_BOX_MOD: i32 = 21;

/// `killQ2Box` loop step: a non-actor hit finishes with
/// `!startSolid && !allSolid`; an actor hit is damaged next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxStep {
    Finish(bool),
    Damage(u32),
}

/// `killQ2Box` trace step (`hit.kind !== "actor"` finishes).
pub fn kill_box_step(hit_actor: Option<u32>, start_solid: bool, all_solid: bool) -> KillBoxStep {
    match hit_actor {
        None => KillBoxStep::Finish(!start_solid && !all_solid),
        Some(actor) => KillBoxStep::Damage(actor),
    }
}

/// `killQ2Box` post-damage verdict on the victim entity (host-supplied).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxVerdict {
    Stop(bool),
    Loop,
}

/// `killQ2Box` verdict after `damage`: `live == None` re-traces
/// (`retained == false` means the retrace no longer holds the victim).
pub fn kill_box_after_removed(retained: bool) -> KillBoxVerdict {
    if retained {
        KillBoxVerdict::Loop
    } else {
        KillBoxVerdict::Stop(true)
    }
}

/// `killQ2Box` verdict for a live victim entity: solid `!= "none"` stops.
pub fn kill_box_after_live(solid_is_none: bool) -> KillBoxVerdict {
    if solid_is_none {
        KillBoxVerdict::Loop
    } else {
        KillBoxVerdict::Stop(false)
    }
}

/// `createQ2SceneryModule` spawn route (`foundation/scenery.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenerySpawn {
    Wall,
    Explosive,
    Explobox,
    Model,
    Banner,
    SatelliteDish,
    DeadSoldier,
    GibHead,
}

/// `createQ2SceneryModule` classname dispatch (`None` = unhandled).
pub fn scenery_spawn_route(classname: &str) -> Option<ScenerySpawn> {
    match classname {
        "func_wall" => Some(ScenerySpawn::Wall),
        "func_explosive" => Some(ScenerySpawn::Explosive),
        "misc_explobox" => Some(ScenerySpawn::Explobox),
        "misc_model" => Some(ScenerySpawn::Model),
        "misc_banner" => Some(ScenerySpawn::Banner),
        "misc_satellite_dish" => Some(ScenerySpawn::SatelliteDish),
        "misc_deadsoldier" => Some(ScenerySpawn::DeadSoldier),
        "misc_gib_head" => Some(ScenerySpawn::GibHead),
        _ => None,
    }
}

/// `sceneryCallbacks` think/use/touch/die registration names.
pub const SCENERY_THINKS: [&str; 4] = ["barrel_explode", "barrel_drop_to_floor", "misc_banner_think", "misc_satellite_dish_think"];
/// `sceneryCallbacks` use names.
pub const SCENERY_USES: [&str; 4] = ["func_wall_use", "func_explosive_spawn", "func_explosive_use", "satellite_use"];
/// `sceneryCallbacks` touch names.
pub const SCENERY_TOUCHES: [&str; 1] = ["barrel_touch"];
/// `sceneryCallbacks` die names.
pub const SCENERY_DIES: [&str; 3] = ["func_explosive_die", "barrel_delay", "misc_deadsoldier_die"];

/// `wall` spawn: brush solid and visible when no `spawnflags & 7` bit set.
pub fn wall_brush(spawnflags: i32) -> bool {
    (spawnflags & 7) == 0
}

/// `wall` spawn: glowing wall sets `spawnflags |= 1` plus the `4 -> 2` bit.
pub fn wall_spawnflags(spawnflags: i32) -> i32 {
    let mut flags = spawnflags;
    if (flags & 7) != 0 {
        flags |= 1;
        if (flags & 4) != 0 {
            flags |= 2;
        }
    }
    flags
}

/// `explosive` spawn: hidden until used when `spawnflags & 1` is set.
pub fn explosive_hidden(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `explosive` spawn: deathmatch removes the entity outright.
pub fn explosive_removed_deathmatch(mode_deathmatch: bool) -> bool {
    mode_deathmatch
}

/// `barrel` spawn health/damage/mass defaults (`maxHealth 10`, `damage 150`, `mass 400`).
pub const BARREL_HEALTH: i32 = 10;
/// `barrel` spawn default damage.
pub const BARREL_DAMAGE: i32 = 150;
/// `barrel` spawn default mass.
pub const BARREL_MASS: f64 = 400.0;

/// `breakApart` debris counts: `min(trunc(mass / 100), 8)` debris-1, then
/// `min(trunc(mass / 25), 16)` debris-2.
pub fn break_apart_debris_counts(mass: f64) -> (usize, usize) {
    let one = ((mass / 100.0).trunc() as i64).min(8).max(0) as usize;
    let two = ((mass / 25.0).trunc() as i64).min(16).max(0) as usize;
    (one, two)
}

/// `blast` explosion type: graph explosion `2` when grounded, else `1`.
pub fn blast_explosion_type(grounded: bool) -> i32 {
    if grounded { 2 } else { 1 }
}

/// `barrelDropToFloor` lift: origin rises one unit before the trace.
pub fn barrel_drop_lift(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 1.0]
}

/// `barrelDropToFloor` trace mask (`0x2020003`) and depth (`-256`).
pub const BARREL_DROP_MASK: i32 = 0x2020003;
/// `barrelDropToFloor` trace depth.
pub const BARREL_DROP_DEPTH: f64 = 256.0;

/// `barrelDropToFloor` commit gate: the trace must have hit.
pub fn barrel_drop_commits(fraction: f64, all_solid: bool) -> bool {
    !all_solid && fraction < 1.0
}

/// `bannerThink` frame: cycles 0..16.
pub fn banner_frame(frame: i32) -> i32 {
    (frame + 1) % 16
}

/// `satelliteThink` end frame: thinks while `frame < 38`.
pub const SATELLITE_END: i32 = 38;
/// `satelliteThink` frame increment.
pub fn satellite_frame(frame: i32) -> i32 {
    frame + 1
}

/// `misc_deadsoldier` spawn frame from `spawnflags` bits `2/4/8/16/32`.
pub fn deadsoldier_frame(spawnflags: i32) -> i32 {
    if (spawnflags & 2) != 0 {
        1
    } else if (spawnflags & 4) != 0 {
        2
    } else if (spawnflags & 8) != 0 {
        3
    } else if (spawnflags & 16) != 0 {
        4
    } else if (spawnflags & 32) != 0 {
        5
    } else {
        0
    }
}

/// `misc_deadsoldier_die` gate: gibs only below `-80` health.
pub fn deadsoldier_die_gate(health: f64) -> bool {
    health <= -80.0
}

#[cfg(test)]
mod q2_scenery_tests {
    use super::*;

    #[test]
    fn debris() {
        assert_eq!(DEBRIS_ANGULAR, 600.0);
        assert_eq!(DEBRIS_LIFETIME, 5.0);
        assert_eq!(debris_z(0.5), 100.0);
        assert_eq!(debris_z(1.0), 200.0);
        assert_eq!(debris_z(0.0), 0.0);
        assert_eq!(debris_lifetime(0.0), 5.0);
        assert_eq!(debris_lifetime(1.0), 10.0);
    }

    #[test]
    fn crush() {
        assert_eq!(CRUSH_MASK, 0x2010003);
        assert_eq!(CRUSH_DAMAGE, 100000);
        assert_eq!(wall_effects(0), 0);
        assert_eq!(wall_effects(8), 0x1000);
        assert_eq!(wall_effects(16), 0x2000);
        assert_eq!(wall_effects(24), 0x3000);
    }
}
