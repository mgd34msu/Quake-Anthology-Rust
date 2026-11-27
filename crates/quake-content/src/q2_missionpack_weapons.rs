// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack weapon definitions. Generated from
//! `src/content/q2/missionpacks/weapons/definitions.ts` (Xatrix + Rogue
//! weapon frames); do not edit by hand.

/// One weapon definition's animation frames.
#[derive(Debug, PartialEq)]
pub struct WeaponFrames {
    pub name: &'static str,
    pub item: &'static str,
    pub classname: &'static str,
    pub ammo: Option<&'static str>,
    pub quantity: i32,
    pub warning: i32,
    pub view_model: &'static str,
    pub world_model: &'static str,
    pub player_model: i32,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub pauses: &'static [i32],
    pub fires: &'static [i32],
    pub repeating: bool,
    pub no_haste: bool,
}

/// Weapon definitions from `xatrixWeaponDefinitions` (3 weapons).
pub const XATRIX_WEAPONS: &[WeaponFrames] = &[
    WeaponFrames {
        name: "trap",
        item: "q2:ammo_trap",
        classname: "ammo_trap",
        ammo: Some("q2:ammo_trap"),
        quantity: 1,
        warning: 1,
        view_model: "models/weapons/v_trap/tris.md2",
        world_model: "models/weapons/g_trap/tris.md2",
        player_model: 0,
        activate_last: 0,
        fire_last: 15,
        idle_last: 48,
        deactivate_last: 48,
        pauses: &[29, 34, 39, 48],
        fires: &[12],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "ionripper",
        item: "q2:weapon_boomer",
        classname: "weapon_boomer",
        ammo: Some("q2:ammo_cells"),
        quantity: 2,
        warning: 10,
        view_model: "models/weapons/v_boomer/tris.md2",
        world_model: "models/weapons/g_boom/tris.md2",
        player_model: 13,
        activate_last: 4,
        fire_last: 6,
        idle_last: 36,
        deactivate_last: 39,
        pauses: &[36],
        fires: &[5],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "phalanx",
        item: "q2:weapon_phalanx",
        classname: "weapon_phalanx",
        ammo: Some("q2:ammo_magslug"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_shotx/tris.md2",
        world_model: "models/weapons/g_shotx/tris.md2",
        player_model: 12,
        activate_last: 5,
        fire_last: 20,
        idle_last: 58,
        deactivate_last: 63,
        pauses: &[29, 42, 55],
        fires: &[7, 8],
        repeating: false,
        no_haste: false,
    },
];

/// Weapon definitions from `rogueWeaponDefinitions` (6 weapons).
pub const ROGUE_WEAPONS: &[WeaponFrames] = &[
    WeaponFrames {
        name: "tesla",
        item: "q2:ammo_tesla",
        classname: "ammo_tesla",
        ammo: Some("q2:ammo_tesla"),
        quantity: 1,
        warning: 2,
        view_model: "models/weapons/v_tesla/tris.md2",
        world_model: "models/ammo/am_tesl/tris.md2",
        player_model: 0,
        activate_last: 0,
        fire_last: 8,
        idle_last: 32,
        deactivate_last: 32,
        pauses: &[21],
        fires: &[2],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "proxlauncher",
        item: "q2:weapon_proxlauncher",
        classname: "weapon_proxlauncher",
        ammo: Some("q2:ammo_prox"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_plaunch/tris.md2",
        world_model: "models/weapons/g_plaunch/tris.md2",
        player_model: 15,
        activate_last: 5,
        fire_last: 16,
        idle_last: 59,
        deactivate_last: 64,
        pauses: &[34, 51, 59],
        fires: &[6],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "chainfist",
        item: "q2:weapon_chainfist",
        classname: "weapon_chainfist",
        ammo: None,
        quantity: 0,
        warning: 0,
        view_model: "models/weapons/v_chainf/tris.md2",
        world_model: "models/weapons/g_chainf/tris.md2",
        player_model: 16,
        activate_last: 4,
        fire_last: 32,
        idle_last: 57,
        deactivate_last: 60,
        pauses: &[],
        fires: &[8, 9, 16, 17, 18, 30, 31],
        repeating: false,
        no_haste: true,
    },
    WeaponFrames {
        name: "disintegrator",
        item: "q2:weapon_disintegrator",
        classname: "weapon_disintegrator",
        ammo: Some("q2:ammo_disruptor"),
        quantity: 1,
        warning: 5,
        view_model: "models/weapons/v_dist/tris.md2",
        world_model: "models/weapons/g_dist/tris.md2",
        player_model: 12,
        activate_last: 4,
        fire_last: 9,
        idle_last: 29,
        deactivate_last: 34,
        pauses: &[14, 19, 23],
        fires: &[5],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "etf_rifle",
        item: "q2:weapon_etf_rifle",
        classname: "weapon_etf_rifle",
        ammo: Some("q2:ammo_flechettes"),
        quantity: 1,
        warning: 30,
        view_model: "models/weapons/v_etf_rifle/tris.md2",
        world_model: "models/weapons/g_etf_rifle/tris.md2",
        player_model: 13,
        activate_last: 4,
        fire_last: 7,
        idle_last: 37,
        deactivate_last: 41,
        pauses: &[18, 28],
        fires: &[6, 7],
        repeating: false,
        no_haste: false,
    },
    WeaponFrames {
        name: "heatbeam",
        item: "q2:weapon_plasmabeam",
        classname: "weapon_plasmabeam",
        ammo: Some("q2:ammo_cells"),
        quantity: 2,
        warning: 10,
        view_model: "models/weapons/v_beamer/tris.md2",
        world_model: "models/weapons/g_beamer/tris.md2",
        player_model: 14,
        activate_last: 8,
        fire_last: 12,
        idle_last: 39,
        deactivate_last: 44,
        pauses: &[35],
        fires: &[9, 10, 11, 12],
        repeating: false,
        no_haste: false,
    },
];

/// All missionpack weapon tables by variable name.
pub const MISSIONPACK_WEAPONS: &[(&str, &[WeaponFrames])] = &[
    ("xatrixWeaponDefinitions", XATRIX_WEAPONS),
    ("rogueWeaponDefinitions", ROGUE_WEAPONS),
];

/// Total missionpack weapons.
pub const MISSIONPACK_WEAPON_COUNT: usize = 9;

// ---------------------------------------------------------------------------
// Live fire/think dispatch (`weapons/player.ts` over the definition table).
// Each `*_fire` returns the concrete (damage, speed, effects) bundle the host
// passes to the `q2_missionpack_ai` projectile spec; think helpers return the
// frame mutations the TS `think` performs before generic weapon handling.
// ---------------------------------------------------------------------------

/// Which player weapon fires (TS `fire` switch arms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionWeapon {
    Ionripper,
    Phalanx,
    Proxlauncher,
    Etn,
    Disintegrator,
    Heatbeam,
    Chainfist,
    Trap,
    Tesla,
}

/// Resolve a definition name to its fire arm; `None` for base weapons.
pub fn weapon_arm(name: &str) -> Option<MissionWeapon> {
    match name {
        "ionripper" => Some(MissionWeapon::Ionripper),
        "phalanx" => Some(MissionWeapon::Phalanx),
        "proxlauncher" => Some(MissionWeapon::Proxlauncher),
        "etf_rifle" => Some(MissionWeapon::Etn),
        "disintegrator" => Some(MissionWeapon::Disintegrator),
        "heatbeam" => Some(MissionWeapon::Heatbeam),
        "chainfist" => Some(MissionWeapon::Chainfist),
        "trap" => Some(MissionWeapon::Trap),
        "tesla" => Some(MissionWeapon::Tesla),
        _ => None,
    }
}

/// Whether the weapon uses the throw path (`trap`/`tesla`).
pub fn weapon_is_thrown(name: &str) -> bool {
    matches!(name, "trap" | "tesla")
}

/// Ion ripper bolt: damage 30 (deathmatch) / 50, speed 500, effects 0x100000.
pub fn ion_fire(deathmatch: bool, multiplier: f64) -> (f64, f64, i32) {
    (
        (if deathmatch { 30.0 } else { 50.0 }) * multiplier,
        500.0,
        0x100000,
    )
}

/// Phalanx plasma bolt: damage 70..79 * multiplier, speed 725.
/// `second` selects the frame-8 second shot (radius damage 30 vs 120 * mult).
pub fn phalanx_fire(random: f64, multiplier: f64, second: bool) -> (f64, f64, f64, f64) {
    let damage = (70.0 + (random * 10.0).floor()) * multiplier;
    (
        damage,
        725.0,
        120.0,
        if second { 30.0 } else { 120.0 * multiplier },
    )
}

/// Prox mine: multiplier, speed 600 (TS `prox`).
pub fn prox_fire(multiplier: f64) -> (f64, f64) {
    (multiplier, 600.0)
}

/// Flechette: damage 10 * mult, speed 1150 (rerelease) / 750, kick 3 * mult.
pub fn etf_fire(multiplier: f64, rerelease: bool) -> (f64, f64, f64) {
    (
        10.0 * multiplier,
        if rerelease { 1150.0 } else { 750.0 },
        3.0 * multiplier,
    )
}

/// Disintegrator tracker: rerelease 45 (DM) / 135, classic 30 (DM) / 45; speed 1000.
pub fn tracker_fire(deathmatch: bool, rerelease: bool, multiplier: f64) -> (f64, f64) {
    let base = if rerelease {
        if deathmatch {
            45.0
        } else {
            135.0
        }
    } else if deathmatch {
        30.0
    } else {
        45.0
    };
    (base * multiplier, 1000.0)
}

/// Heat beam: damage 15 * mult, kick 75 (DM) / 30.
pub fn heatbeam_fire(deathmatch: bool, multiplier: f64) -> (f64, f64) {
    (
        15.0 * multiplier,
        if deathmatch { 75.0 } else { 30.0 } * multiplier,
    )
}

/// Chainfist classic: 30 (DM) / 15 * mult, reach 64, knock 50, flags 72.
pub fn chainfist_classic(deathmatch: bool, multiplier: f64) -> (f64, f64, f64, i32) {
    (
        (if deathmatch { 30.0 } else { 15.0 }) * multiplier,
        64.0,
        50.0,
        64 | 8,
    )
}

/// Chainfist rerelease: 15 (DM) / 7 * mult, knock 100 (`p_rogue_weapon.cpp`), flags 72.
pub fn chainfist_rerelease(deathmatch: bool, multiplier: f64) -> (f64, f64, i32) {
    (
        (if deathmatch { 15.0 } else { 7.0 }) * multiplier,
        100.0,
        64 | 8,
    )
}

/// Trap/tesla throw speeds (rerelease): trap 300..700 over 5s, tesla 400..800 over 3s,
/// floor `minimum` when dead. Returns (speed trunc, target wait).
pub fn throw_speed_rerelease(trap: bool, timer: f64, dead: bool) -> (f64, f64) {
    let (duration, minimum, maximum) = if trap {
        (5.0, 300.0, 700.0)
    } else {
        (3.0, 400.0, 800.0)
    };
    let speed = if dead {
        minimum
    } else {
        (minimum + ((duration - timer) * (maximum - minimum)) / duration).min(maximum)
    };
    (speed.trunc(), if trap { 5.0 } else { 3.0 })
}

/// Trap/tesla throw speed (classic): `400 + ((3 - timer) * 400) / 3`, tesla caps at 800.
pub fn throw_speed_classic(trap: bool, timer: f64) -> f64 {
    let charged = 400.0 + ((3.0 - timer) * 400.0) / 3.0;
    (if trap { charged } else { charged.min(800.0) }).trunc()
}

/// Classic throw sound/hold/fire frames: trap (5,11,12), tesla (99,1,2).
pub fn throw_frames(trap: bool) -> (i32, i32, i32) {
    if trap {
        (5, 11, 12)
    } else {
        (99, 1, 2)
    }
}

/// Classic chainfist think frame snap (13/23 -> 32).
pub fn chainfist_think_frame(frame: i32) -> i32 {
    if frame == 13 || frame == 23 {
        32
    } else {
        frame
    }
}

/// Classic chainfist redirect: continues into 13/23/32 -> 6; frame 6 rolls by chance.
pub fn chainfist_redirect(frame: i32, last_sequence: i32, chance: f64) -> Option<i32> {
    if frame == 6 {
        let mut roll = chance;
        if last_sequence == 13 {
            roll -= 0.34;
        } else if last_sequence == 23 {
            roll += 0.33;
        } else if last_sequence == 32 && roll >= 0.33 {
            roll += 0.34;
        }
        if roll < 0.33 {
            Some(14)
        } else if roll < 0.66 {
            Some(24)
        } else {
            None
        }
    } else {
        None
    }
}

/// Chainfist smoke chance (frame 42/51, not hand-center, random < 0.4, roll != 0).
/// `roll` is `floor(random * 8)`.
pub fn chainfist_smoke(frame: i32, roll: i32, hand_center: bool, random: f64) -> bool {
    (frame == 42 || frame == 51) && roll != 0 && !hand_center && random < 0.4
}

/// Heatbeam classic think: firing holds at 9 while ammo >= 2 and attack continues,
/// else snaps to 13; viewmodel switches to `v_beamer2`.
pub fn heatbeam_think_frame(frame: i32, firing: bool, ammo: i32, continues: bool) -> i32 {
    if !firing {
        return frame;
    }
    if ammo >= 2 && continues {
        if frame >= 13 {
            9
        } else {
            frame
        }
    } else {
        13
    }
}

/// ETF classic think: firing with empty ammo snaps to frame 8; frame 8 re-arms to 6.
pub fn etf_think_frame(frame: i32, firing: bool, ammo: i32, continues: bool) -> Option<i32> {
    if firing && ammo <= 0 {
        Some(8)
    } else if frame == 8 && continues {
        Some(6)
    } else {
        None
    }
}

/// ETF rerelease: not continuing snaps to 8; frame toggles 6 <-> 7.
pub fn etf_rerelease_frame(frame: i32, continues: bool) -> Option<i32> {
    if !continues {
        Some(8)
    } else if frame == 6 {
        Some(7)
    } else if frame == 7 {
        Some(6)
    } else {
        None
    }
}

/// Progress-shot offset x by hand: 8 (left), 6 (center), else 2nd-notch offset.
pub fn etf_offset(frame: i32, hand: &str) -> f64 {
    let side = match hand {
        "left" => -1.0,
        "center" => 0.0,
        _ => 1.0,
    };
    (if frame == 6 { 8.0 } else { 6.0 }) * side
}

/// Rerelease definitions drift (TS `register`): ionripper, heatbeam, chainfist, etf.
pub fn rerelease_definition_drift(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "ionripper" => Some(("activateLast=5,fireLast=7,fires=[6]", "ionripper")),
        "heatbeam" => Some(("repeating,idleLast=42,deactivateLast=47", "heatbeam")),
        "chainfist" => Some(("repeating", "chainfist")),
        "etf_rifle" => Some(("repeating", "etf_rifle")),
        _ => None,
    }
}

/// Looks up a weapon by table and name.
pub fn missionpack_weapon(table: &str, name: &str) -> Option<&'static WeaponFrames> {
    MISSIONPACK_WEAPONS
        .iter()
        .find(|(n, _)| *n == table)
        .and_then(|(_, weapons)| weapons.iter().find(|w| w.name == name))
}

// ---------------------------------------------------------------------------
// Live `Weapon_Generic` callbacks (`missionpacks/weapons/player.ts`):
// `tracker` (disintegrator), `heat` (heatbeam) and `chainfist` fire arms
// plus the rerelease/classic think frame hooks. Pure decision kernels;
// the host owns traces, projectile creation, damage and loop sounds.
// ---------------------------------------------------------------------------

/// Tracker trace masks (`tracker`): rerelease `0x46004003`, classic `0x6000003`.
pub const TRACKER_MASK_RERELEASE: i32 = 0x46004003;
/// Tracker classic mask.
pub const TRACKER_MASK_CLASSIC: i32 = 0x6000003;
/// Tracker probe length.
pub const TRACKER_PROBE_LENGTH: f64 = 8192.0;
/// Tracker retry box half-extent.
pub const TRACKER_RETRY_EXTENT: f64 = 16.0;
/// Tracker flash.
pub const TRACKER_FLASH: i32 = 35;

/// Tracker mask with the players-collide gate stripped.
pub fn tracker_mask(rerelease: bool, players_collide: bool) -> i32 {
    let base = if rerelease {
        TRACKER_MASK_RERELEASE
    } else {
        TRACKER_MASK_CLASSIC
    };
    if rerelease && !players_collide {
        base & !0x40000000
    } else {
        base
    }
}

/// Whether the first trace hit is an actor (retry with the 16 box
/// otherwise). `hit_actor` is whether the first trace hit an actor;
/// `is_world` is the world-actor case.
pub fn tracker_retry(hit_actor: bool, is_world: bool) -> bool {
    !hit_actor || is_world
}

/// Tracker enemy gate: actor, creature/player/damageable, and alive.
pub fn tracker_enemy(
    is_actor: bool,
    creature_or_player: bool,
    damageable: bool,
    health: f64,
) -> bool {
    is_actor && (creature_or_player || damageable) && health > 0.0
}

/// Tracker muzzle flash (35, silenced in rerelease).
pub fn tracker_flash(rerelease: bool, silenced: bool) -> (i32, bool) {
    (TRACKER_FLASH, rerelease && silenced)
}

/// Heatbeam rerelease loop sound.
pub const HEAT_LOOP: &str = "weapons/bfg__l1a.wav";
/// Heatbeam classic viewmodel.
pub const HEAT_CLASSIC_MODEL: &str = "models/weapons/v_beamer2/tris.md2";
/// Heatbeam flash.
pub const HEAT_FLASH: i32 = 33;

/// Heatbeam rerelease frame step: `frame > 12 || frame == 11 -> 8`,
/// else +1.
pub fn heat_rerelease_frame(frame: i32) -> i32 {
    if frame > 12 || frame == 11 {
        8
    } else {
        frame + 1
    }
}

/// Heatbeam rerelease gate: not continuing or ammo < 2 snaps to 13.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeatGate {
    Stop,
    Continue,
    NoAmmo,
}
/// Heatbeam rerelease think gate.
pub fn heat_rerelease_gate(continues: bool, ammo: i32) -> HeatGate {
    if !continues {
        HeatGate::Stop
    } else if ammo < 2 {
        HeatGate::NoAmmo
    } else {
        HeatGate::Continue
    }
}

/// Heatbeam beam offset (`fireHeatBeam` local offset).
pub const HEAT_LOCAL_OFFSET: [f64; 3] = [2.0, 7.0, -3.0];

/// Chainfist rerelease: not continuing on 13/23/>=32 settles to 33.
pub fn chainfist_rerelease_settle(frame: i32, continues: bool) -> Option<i32> {
    if !continues && (frame == 13 || frame == 23 || frame >= 32) {
        Some(33)
    } else {
        None
    }
}

/// Chainfist rerelease loop step: 12->14, 22->24, >=32->7 while continuing.
pub fn chainfist_rerelease_step(frame: i32, continues: bool) -> i32 {
    if !continues {
        return frame;
    }
    match frame {
        12 => 14,
        22 => 24,
        f if f >= 32 => 7,
        f => f,
    }
}

/// Chainfist rerelease pain nibble: `-0.005 - random * 0.07`.
pub fn chainfist_pain_nibble(random: f64) -> f64 {
    -(0.005 + random * 0.07)
}

/// Chainfist rerelease melee sounds / flags.
pub const CHAINFIST_FLAGS: i32 = 64 | 8;
/// Chainfist rerelease slice sound.
pub const CHAINFIST_SLICE_SOUND: &str = "weapons/sawslice.wav";
/// Chainfist rerelease slice debounce.
pub const CHAINFIST_SOUND_DEBOUNCE: f64 = 0.5;
/// Chainfist rerelease radial target cap.
pub const CHAINFIST_TARGET_CAP: usize = 4;
/// Chainfist rerelease expansion shell.
pub const CHAINFIST_EXPAND: f64 = 23.0;
/// Chainfist rerelease closest-point range.
pub const CHAINFIST_RANGE: f64 = 24.0;
/// Chainfist shrink for the intersection check.
pub const CHAINFIST_SHRINK: f64 = 2.0;
/// Chainfist facing-dot gate.
pub const CHAINFIST_DOT_GATE: f64 = 0.7;

/// Chainfist AABB gate: expanded own-box overlap, closest range, facing.
/// `mind`/`maxd` are the target box, `own_min`/`own_max` the owner's.
pub fn chainfist_aabb_gate(
    mind: [f64; 3],
    maxd: [f64; 3],
    own_min: [f64; 3],
    own_max: [f64; 3],
    closest_dist: f64,
    dot_value: f64,
) -> bool {
    if mind[0] > own_max[0] + CHAINFIST_EXPAND
        || maxd[0] < own_min[0] - CHAINFIST_EXPAND
        || mind[1] > own_max[1] + CHAINFIST_EXPAND
        || maxd[1] < own_min[1] - CHAINFIST_EXPAND
        || mind[2] > own_max[2] + CHAINFIST_EXPAND
        || maxd[2] < own_min[2] - CHAINFIST_EXPAND
    {
        return false;
    }
    if closest_dist > CHAINFIST_RANGE {
        return false;
    }
    let intersect = mind[0] + CHAINFIST_SHRINK <= own_max[0] - CHAINFIST_SHRINK
        && maxd[0] - CHAINFIST_SHRINK >= own_min[0] + CHAINFIST_SHRINK
        && mind[1] + CHAINFIST_SHRINK <= own_max[1] - CHAINFIST_SHRINK
        && maxd[1] - CHAINFIST_SHRINK >= own_min[1] + CHAINFIST_SHRINK
        && mind[2] + CHAINFIST_SHRINK <= own_max[2] - CHAINFIST_SHRINK
        && maxd[2] - CHAINFIST_SHRINK >= own_min[2] + CHAINFIST_SHRINK;
    if !intersect && dot_value < CHAINFIST_DOT_GATE {
        return false;
    }
    true
}

/// Chainfist classic trace reach / mask.
pub const CHAINFIST_CLASSIC_REACH: f64 = 64.0;
/// Chainfist classic lunge impulse.
pub const CHAINFIST_LUNGE: f64 = 75.0;
/// Chainfist classic wall effect.
pub const CHAINFIST_WALL_EFFECT: &str = "q2:gunshot";

/// Classic chainfist think redirect after `generic`: into 13/23/32
/// continuing arms `last_sequence` and enters 6.
pub fn chainfist_classic_arm(frame: i32, continues: bool) -> Option<(i32, i32)> {
    if continues && (frame == 13 || frame == 23 || frame == 32) {
        Some((6, frame))
    } else {
        None
    }
}

/// ETF rerelease think frame (shared with `etf_rerelease_frame`):
/// not continuing snaps to 8. Re-exported host name for the generic step.
pub fn etf_think_rerelease(frame: i32, continues: bool) -> Option<i32> {
    etf_rerelease_frame(frame, continues)
}

// ---------------------------------------------------------------------------
// Live register / fire / think / throw (`weapons/player.ts`).
// ---------------------------------------------------------------------------

/// Rogue classic fallback order (`weapons.register`).
pub const ROGUE_FALLBACK_ORDER: &[&str] = &[
    "railgun",
    "heatbeam",
    "etf_rifle",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "blaster",
];

/// Rerelease fallback order (`registerQ2MissionPackArmory`).
pub const RERELEASE_FALLBACK_ORDER: &[&str] = &[
    "disintegrator",
    "railgun",
    "heatbeam",
    "ionripper",
    "hyperblaster",
    "etf_rifle",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "phalanx",
    "rocketlauncher",
    "grenadelauncher",
    "proxlauncher",
    "chainfist",
    "blaster",
];

/// Classic Xatrix selection: ionripper requests hyperblaster, phalanx
/// requests railgun (`weapons.register` `selection.choose`).
pub fn selection_requested(weapon_name: &str) -> Option<&'static str> {
    match weapon_name {
        "ionripper" => Some("hyperblaster"),
        "phalanx" => Some("railgun"),
        _ => None,
    }
}

/// Selection gate for ionripper (hyperblaster): needs the item and the
/// current weapon to be the requested one.
pub fn ionripper_selected(has_item: bool, current_weapon: &str) -> bool {
    has_item && current_weapon == "hyperblaster"
}

/// Selection gate for phalanx (railgun): needs the item; with no slugs it
/// falls back to magslug possession, otherwise the current weapon check.
pub fn phalanx_selected(
    has_item: bool,
    has_slugs: bool,
    has_magslug: bool,
    current_weapon: &str,
) -> bool {
    if !has_item {
        return false;
    }
    if !has_slugs {
        return has_magslug;
    }
    current_weapon == "railgun"
}

/// Throw definition (`weapons.register` held extension + `think`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThrowDefinition {
    pub sound_frame: i32,
    pub hold_frame: i32,
    pub fire_frame: i32,
    pub cock_sound: &'static str,
    pub hold_sound: &'static str,
    pub explode: bool,
    pub wrap_before_pause: bool,
    pub release_held: bool,
}

/// Throw definition for trap/tesla (`think` throw struct).
pub fn throw_definition(name: &str, rerelease: bool) -> Option<ThrowDefinition> {
    let trap = name == "trap";
    let tesla = name == "tesla";
    if !trap && !tesla {
        return None;
    }
    let (sound_frame, hold_frame, fire_frame) = if trap { (5, 11, 12) } else { (99, 1, 2) };
    Some(ThrowDefinition {
        sound_frame,
        hold_frame,
        fire_frame,
        cock_sound: "weapons/trapcock.wav",
        hold_sound: if trap { "weapons/traploop.wav" } else { "" },
        explode: trap && !rerelease,
        wrap_before_pause: !trap,
        release_held: !trap,
    })
}

/// Tesla classic viewmodel (`think`: frames 2..8 show `v_tesla2`).
pub fn tesla_classic_viewmodel(frame: i32, trap: bool, rerelease: bool) -> Option<&'static str> {
    if trap || rerelease {
        return None;
    }
    if frame > 1 && frame < 9 {
        Some("models/weapons/v_tesla2/tris.md2")
    } else {
        None
    }
}

/// Chainfist loop sound (`think` `setLoop` by phase).
pub fn chainfist_loop(phase: &str) -> &'static str {
    match phase {
        "firing" => "weapons/sawhit.wav",
        "dropping" => "",
        _ => "weapons/sawidle.wav",
    }
}

/// Throw pitch clamp for rerelease (`max(-62.5, angles.x)`).
pub fn throw_pitch_clamp(angle_x: f64) -> f64 {
    angle_x.max(-62.5)
}

/// ETF random kick component (`(random*2-1)*0.85`).
pub fn etf_kick_component(random: f64) -> f64 {
    (random * 2.0 - 1.0) * 0.85
}

/// Trap damage (`125 * multiplier`).
pub fn trap_damage(multiplier: f64) -> f64 {
    125.0 * multiplier
}

/// Tesla damage (`multiplier`).
pub fn tesla_damage(multiplier: f64) -> f64 {
    multiplier
}

/// Prox flash (rerelease 31 / classic 6).
pub fn prox_flash(rerelease: bool) -> i32 {
    if rerelease {
        31
    } else {
        6
    }
}

/// Ion flash.
pub const ION_FLASH: i32 = 16;
/// Phalanx first-shot flash.
pub const PHALANX_FLASH_FIRST: i32 = 18;
/// Phalanx second-shot flash (rerelease).
pub const PHALANX_FLASH_SECOND: i32 = 20;
/// ETF flash.
pub const ETF_FLASH: i32 = 30;
/// ETF rerelease frame-7 flash.
pub const ETF_FLASH_RERELEASE_7: i32 = 32;

/// Phalanx angle offset (`second ? -1.5 : 1.5`).
pub fn phalanx_angle_offset(second: bool) -> f64 {
    if second {
        -1.5
    } else {
        1.5
    }
}

/// Phalanx second shot (`state.frame == 8`).
pub fn phalanx_second(frame: i32) -> bool {
    frame == 8
}

/// Ion aim spread (`random*2-1`).
pub fn ion_aim_spread(random: f64) -> f64 {
    random * 2.0 - 1.0
}

/// Chainfist smoke emission origin (`project {8,8,-4}`).
pub const CHAINFIST_SMOKE_OFFSET: [f64; 3] = [8.0, 8.0, -4.0];
/// Chainfist smoke effect id.
pub const CHAINFIST_SMOKE_EFFECT: &str = "q2:chainfist_smoke";
/// Chainfist rerelease smoke origin (`project {8,8,-4}` as well).
pub const CHAINFIST_SMOKE_OFFSET_RERELEASE: [f64; 3] = [8.0, 8.0, -4.0];

/// Whether the chainfist smoke gate fires for a think frame.
/// `roll = floor(random*8)` must be non-zero.
pub fn chainfist_smoke_gate(frame: i32, roll: i32, hand_center: bool, random: f64) -> bool {
    chainfist_smoke(frame, roll, hand_center, random)
}

/// Heatbeam classic viewmodel offset (`v_beamer2` while firing).
pub fn heatbeam_classic_viewmodel(firing: bool) -> Option<&'static str> {
    if firing {
        Some(HEAT_CLASSIC_MODEL)
    } else {
        None
    }
}

/// Trap/tesla projectile kick (trap 0 for classic tesla side offset).
pub fn throw_side_offset(hand: &str) -> f64 {
    match hand {
        "left" => 4.0,
        "center" => 0.0,
        _ => -4.0,
    }
}

/// Throw no-ammo gate: trap with no ammo and not held.
pub fn throw_needs_no_ammo(trap: bool, ammo: i32, held: bool) -> bool {
    trap && ammo == 0 && !held
}

// ---------------------------------------------------------------------------
// Live hook seams (`missionpacks/types.ts` + `monsters/types.ts`).
// The host owns world trace, `game.create`/`game.schedule`, combat damage
// and `Q2MissionPackProjectileHooks` lookups; these traits are shaped
// exactly as in TS so the generated projectile/weapon providers plug in.
// ---------------------------------------------------------------------------

use crate::q2_missionpack_state::{ActorId, Q2Entity, Q2GameServices, Vec3};

/// `Q2MissionPackPlayerEffect` (`missionpacks/types.ts`): tracker-pain,
/// nuke-blind, ir, and sphere-camera effects. Content-local mirror of
/// `quake_contracts::session::Q2MissionPackPlayerEffect` over the content
/// actor/vector aliases (see `MissionPackEntityEvent` precedent in
/// `q2_missionpack_state`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackPlayerEffect {
    TrackerPain {
        actor: ActorId,
        until: f64,
    },
    NukeBlind {
        actor: ActorId,
        until: f64,
    },
    Ir {
        actor: ActorId,
        until: f64,
    },
    SphereCamera {
        actor: ActorId,
        sphere: Option<ActorId>,
        origin: Vec3,
        angles: Vec3,
    },
}

impl Q2MissionPackPlayerEffect {
    /// Source `kind` string.
    pub fn kind(&self) -> &'static str {
        match self {
            Q2MissionPackPlayerEffect::TrackerPain { .. } => "tracker-pain",
            Q2MissionPackPlayerEffect::NukeBlind { .. } => "nuke-blind",
            Q2MissionPackPlayerEffect::Ir { .. } => "ir",
            Q2MissionPackPlayerEffect::SphereCamera { .. } => "sphere-camera",
        }
    }

    /// Effect actor.
    pub fn actor(&self) -> ActorId {
        match self {
            Q2MissionPackPlayerEffect::TrackerPain { actor, .. }
            | Q2MissionPackPlayerEffect::NukeBlind { actor, .. }
            | Q2MissionPackPlayerEffect::Ir { actor, .. }
            | Q2MissionPackPlayerEffect::SphereCamera { actor, .. } => *actor,
        }
    }
}

/// `Q2MissionPackProjectileHooks` (`missionpacks/types.ts`): projectile
/// provider seam. `base` is the shared `Q2Ballistics` seam (see
/// `MissionPackBallistics` in `q2_missionpack_state`); `strongMines`
/// and `gravity` are optional knobs; `monster` resolves a monster
/// context for tracker-gib checks; `playerEffect` forwards player effects.
pub trait Q2MissionPackProjectileHooks {
    fn base(&self) -> &dyn crate::q2_missionpack_state::MissionPackBallistics;
    fn strong_mines(&self) -> bool;
    fn gravity(&self) -> Option<f64> {
        None
    }
    fn monster(&self, actor: ActorId) -> Option<Q2Entity>;
    fn player_effect(&mut self, effect: Q2MissionPackPlayerEffect);
}

/// `Q2MissionPackMonsterWeapons` (`monsters/types.ts`): the eight
/// monster `fire*` projectile entry points. `self_actor` mirrors TS
/// `self: Pick<Q2Entity, "actor">`; `turn_fraction` is the optional
/// heat-rocket turn factor (default 0.075). Implementations live in
/// the generated projectile providers (`bolts.ts` `Q2MissionPackBolts`).
pub trait Q2MissionPackMonsterWeapons {
    fn fire_ion_ripper(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> Q2Entity;
    fn fire_blue_blaster(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> Q2Entity;
    fn fire_heat_rocket(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
        turn_fraction: f64,
    ) -> Q2Entity;
    fn fire_plasma(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> Q2Entity;
    fn fire_blaster2(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> Q2Entity;
    fn fire_tracker(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        enemy: Option<ActorId>,
    ) -> Q2Entity;
    fn fire_flechette(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        kick: f64,
    ) -> Q2Entity;
    fn fire_heat_beam(
        &mut self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        offset: Vec3,
        damage: f64,
        kick: f64,
    );
}

/// Heat-rocket turn default (`turnFraction = 0.075`).
pub const HEAT_ROCKET_TURN: f64 = 0.075;

// ---------------------------------------------------------------------------
// Live `Q2MissionPackWeapons` (`missionpacks/weapons/player.ts`).
// The class only needs `Q2MissionPackProjectiles` for its fire arms, so the
// live layer here is pure: a registration plan the host installs into the
// `Q2Weapons` authority plus fire/think/held plans built from the kernels
// above. Projectiles, traces, inventory reads and state writes stay host-
// side behind the seams below and are never faked.
// ---------------------------------------------------------------------------

use crate::q2_missionpack_items::MissionPack;
use crate::q2_missionpack_state::Edition;
use crate::q2_weapons::WeaponExtensionKind;

/// One live `Q2WeaponExtension` row (`Q2MissionPackWeapons::register`).
/// Effective frames apply the rerelease drift TS applies per definition.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackWeaponLiveRow {
    pub name: String,
    pub item: &'static str,
    pub classname: &'static str,
    pub ammo: Option<&'static str>,
    pub quantity: i32,
    pub warning: i32,
    pub view_model: &'static str,
    pub world_model: &'static str,
    pub player_model: i32,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub fires: Vec<i32>,
    pub repeating: bool,
    pub no_haste: bool,
    /// `trap`/`tesla` fire through the held `throw` path (`held` extension).
    pub is_thrown: bool,
    /// `fire` switch arm (`weapon_arm`); `None` has no arm (host rejects).
    pub fire_arm: Option<MissionWeapon>,
    /// `fire` + `think` always; `held` only for the throw path; `selection`
    /// only for the classic Xatrix aliases.
    pub extension: WeaponExtensionKind,
    /// Classic Xatrix selection alias (`selection_requested`).
    pub selection_requested: Option<&'static str>,
    /// Which selection gate applies (`ionripper_selected` /
    /// `phalanx_selected` kernels).
    pub selection_gate: Option<MissionWeapon>,
}

/// `Q2MissionPackWeapons::register` output: rows in definition order plus
/// the rogue fallback order (`ROGUE_FALLBACK_ORDER`).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackRegistrationPlan {
    pub pack: MissionPack,
    pub edition: Edition,
    pub rows: Vec<MissionPackWeaponLiveRow>,
    pub fallback_order: Option<Vec<String>>,
}

/// Pure `register`: effective rows for a pack/edition + fallback order.
/// Mirrors `effective_weapon` drift values in `q2_missionpacks`.
pub fn missionpack_registration_plan(
    pack: MissionPack,
    edition: Edition,
) -> MissionPackRegistrationPlan {
    let table: &[WeaponFrames] = match pack {
        MissionPack::Xatrix => XATRIX_WEAPONS,
        MissionPack::Rogue => ROGUE_WEAPONS,
    };
    let rerelease = edition == Edition::Rerelease;
    let mut rows = Vec::new();
    for def in table {
        let (activate_last, fire_last, fires, repeating, idle_last, deactivate_last) = if rerelease
        {
            match def.name {
                "ionripper" => (
                    5,
                    7,
                    vec![6],
                    def.repeating,
                    def.idle_last,
                    def.deactivate_last,
                ),
                "heatbeam" => (
                    def.activate_last,
                    def.fire_last,
                    def.fires.to_vec(),
                    true,
                    42,
                    47,
                ),
                "chainfist" | "etf_rifle" => (
                    def.activate_last,
                    def.fire_last,
                    def.fires.to_vec(),
                    true,
                    def.idle_last,
                    def.deactivate_last,
                ),
                _ => (
                    def.activate_last,
                    def.fire_last,
                    def.fires.to_vec(),
                    def.repeating,
                    def.idle_last,
                    def.deactivate_last,
                ),
            }
        } else {
            (
                def.activate_last,
                def.fire_last,
                def.fires.to_vec(),
                def.repeating,
                def.idle_last,
                def.deactivate_last,
            )
        };
        let is_thrown = weapon_is_thrown(def.name);
        let selection_requested = if !rerelease && pack == MissionPack::Xatrix {
            selection_requested(def.name)
        } else {
            None
        };
        let selection_gate = if selection_requested.is_some() {
            Some(match def.name {
                "ionripper" => MissionWeapon::Ionripper,
                _ => MissionWeapon::Phalanx,
            })
        } else {
            None
        };
        rows.push(MissionPackWeaponLiveRow {
            name: def.name.to_string(),
            item: def.item,
            classname: def.classname,
            ammo: def.ammo,
            quantity: def.quantity,
            warning: def.warning,
            view_model: def.view_model,
            world_model: def.world_model,
            player_model: def.player_model,
            activate_last,
            fire_last,
            idle_last,
            deactivate_last,
            fires,
            repeating,
            no_haste: def.no_haste,
            is_thrown,
            fire_arm: weapon_arm(def.name),
            extension: WeaponExtensionKind {
                has_think: true,
                has_held: is_thrown,
                has_selection: selection_gate.is_some(),
            },
            selection_requested,
            selection_gate,
        });
    }
    MissionPackRegistrationPlan {
        pack,
        edition,
        rows,
        fallback_order: if pack == MissionPack::Rogue {
            Some(ROGUE_FALLBACK_ORDER.iter().map(|s| s.to_string()).collect())
        } else {
            None
        },
    }
}

/// Live weapons-registry seam (`Q2Weapons::register` + `setFallbackOrder`).
/// The host registers each row (with its `WeaponExtensionKind`) and the
/// rogue fallback order; duplicate/invalid names fail on the host side.
pub trait MissionPackWeaponsRegistryHost {
    fn register_weapon_row(&mut self, row: &MissionPackWeaponLiveRow) -> Result<(), String>;
    fn set_fallback_order(&mut self, order: &[&str]) -> Result<(), String>;
}

/// `Q2MissionPackWeapons::register` live: install every row, then the
/// rogue fallback order. Returns the installed plan.
pub fn register_missionpack_weapons_live<H: MissionPackWeaponsRegistryHost>(
    host: &mut H,
    pack: MissionPack,
    edition: Edition,
) -> Result<MissionPackRegistrationPlan, String> {
    let plan = missionpack_registration_plan(pack, edition);
    for row in &plan.rows {
        host.register_weapon_row(row)?;
    }
    if let Some(order) = &plan.fallback_order {
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        host.set_fallback_order(&order)?;
    }
    Ok(plan)
}

/// Pure fire inputs (`Q2WeaponContext` subset the arms read).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackFireInputs {
    pub name: String,
    pub rerelease: bool,
    pub deathmatch: bool,
    pub multiplier: f64,
    pub frame: i32,
    pub quantity: i32,
    pub ammo: i32,
    pub continues_attack: bool,
    pub hand: String,
    pub silenced: bool,
    pub players_collide: bool,
    pub angles: Vec3,
    /// `self.viewHeight` (ETF classic manual start base).
    pub view_height: f64,
    /// `hooks.lagCompensation.kind === "history"` (tracker/heat lag window).
    pub lag_history: bool,
}

/// Fixed kick angles (`weapons.kick`) per fire arm (ETF/heat kicks are
/// random/zero and stored in their own plans).
pub const PROX_KICK_ANGLES: [f64; 3] = [-1.0, 0.0, 0.0];
/// Ion ripper kick angles.
pub const ION_KICK_ANGLES: [f64; 3] = [-3.0, 0.0, 0.0];
/// Phalanx kick angles.
pub const PHALANX_KICK_ANGLES: [f64; 3] = [-2.0, 0.0, 0.0];
/// Disintegrator tracker kick angles.
pub const TRACKER_KICK_ANGLES: [f64; 3] = [-1.0, 0.0, 0.0];
/// Chainfist classic kick angles (rerelease never kicks).
pub const CHAINFIST_KICK_ANGLES: [f64; 3] = [-1.0, 0.0, 0.0];
/// Zero kick (heat, ETF no-ammo, chainfist rerelease no-op).
pub const ZERO_KICK: [f64; 3] = [0.0, 0.0, 0.0];

/// Tesla classic custom start up term: `up * (viewHeight - 22)`.
pub const TESLA_CLASSIC_UP_BASE: f64 = 22.0;

/// ETF classic manual start: `origin + {0,0,viewHeight} + forward * 15
/// + right * side + up * -8`.
pub const ETF_CLASSIC_FORWARD: f64 = 15.0;
/// ETF classic manual start up term.
pub const ETF_CLASSIC_UP: f64 = -8.0;

/// `prox` (`fireProx`): kick is `forward * -2` with angles `{-1,0,0}`;
/// classic increments the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ProxFirePlan {
    pub multiplier: f64,
    pub speed: f64,
    pub proj_offset: Vec3,
    pub clamped_angles: bool,
    pub kick_forward_scale: f64,
    pub kick_angles: [f64; 3],
    pub flash: i32,
    pub classic_frame_increment: bool,
    /// `weapons.playerNoise` (`"weapon"`).
    pub noise: bool,
}

/// `ion` (`fireIonRipper`): aim yaw spreads by `random*2-1`; kick is
/// `forward * -3` with angles `{-3,0,0}`.
#[derive(Clone, Debug, PartialEq)]
pub struct IonFirePlan {
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
    pub aim_spread: f64,
    pub proj_offset: Vec3,
    pub kick_forward_scale: f64,
    pub kick_angles: [f64; 3],
    /// Kick forward follows the spread aim (classic) or the raw angles
    /// (rerelease): `rerelease ? input.angles : aim`.
    pub kick_uses_spread_aim: bool,
    pub flash: i32,
    pub classic_frame_increment: bool,
    /// `weapons.playerNoise` (`"weapon"`).
    pub noise: bool,
}

/// `phalanx` (`firePlasma`): second shot on frame 8 consumes and (in
/// rerelease) flashes 20; otherwise flash 18 plus player noise.
#[derive(Clone, Debug, PartialEq)]
pub struct PhalanxFirePlan {
    pub second: bool,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub yaw_offset: f64,
    pub proj_offset: Vec3,
    pub project_angles: bool,
    pub direction_from_project: bool,
    pub kick_forward_scale: f64,
    pub kick_angles: [f64; 3],
    pub flash: Option<i32>,
    pub consume_now: bool,
    pub classic_frame_increment: bool,
    pub noise: bool,
}

/// `etf` (`fireFlechette`): rerelease stops on frame 8 without attack;
/// insufficient ammo kicks zero and reports no-ammo. Otherwise the plan
/// carries the random kick, side offset and flechette bundle. Classic
/// starts manually (`origin + forward*15 + right*side + up*-8`,
/// direction forward); rerelease projects with `proj_offset`.
#[derive(Clone, Debug, PartialEq)]
pub enum EtfFirePlan {
    Stop {
        frame: i32,
    },
    NoAmmo {
        frame: i32,
        /// `weapons.kick(context, zero, zero)` before `noAmmo`.
        kick_origin: [f64; 3],
        kick_angles: [f64; 3],
    },
    Fire {
        damage: f64,
        speed: f64,
        kick: f64,
        kick_origin: Vec3,
        kick_angles: Vec3,
        side: f64,
        proj_offset: Vec3,
        /// Classic manual start (`!rerelease`): `origin + {0,0,viewHeight}
        /// + forward*15 + right*side + up*-8`, direction forward.
        classic_manual: bool,
        /// Classic manual start forward term (`ETF_CLASSIC_FORWARD`).
        classic_forward: f64,
        /// Classic manual start up term (`ETF_CLASSIC_UP`).
        classic_up: f64,
        /// `self.viewHeight` classic start base (classic only).
        classic_view_height: f64,
        flash: i32,
        powerup_sound: bool,
        consume_qty: i32,
        consume_rerelease: bool,
        classic_frame_increment: bool,
        /// `weapons.playerNoise` (`"weapon"`).
        noise: bool,
    },
}

/// `tracker` (`fireTracker`): host traces `probe_length` along the
/// projection with `mask`, retrying with `retry_box` on a non-actor hit;
/// run `tracker_enemy` on the trace head before `fireTracker`.
/// `muzzle_silenced` is the `muzzleflash` emit flag.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackerFirePlan {
    pub damage: f64,
    pub speed: f64,
    pub mask: i32,
    pub probe_length: f64,
    pub retry_box: f64,
    pub proj_offset: Vec3,
    pub kick_forward_scale: f64,
    pub kick_angles: [f64; 3],
    /// `rerelease && hooks.lagCompensation.kind === "history"`: host wraps
    /// the trace/`fireTracker` in `lagCompensation.begin`/`restore`.
    pub lag_begin: bool,
    pub muzzle_flash: i32,
    pub muzzle_silenced: bool,
    pub consume_qty: i32,
    pub consume_rerelease: bool,
    pub classic_frame_increment: bool,
    /// `weapons.playerNoise` (`"weapon"`).
    pub noise: bool,
}

/// `heat` (`fireHeatBeam`): rerelease gates on `heat_rerelease_gate`
/// (stop frame 13, or no-ammo); otherwise the beam bundle. Classic
/// increments the frame and switches the viewmodel inside `fire`.
#[derive(Clone, Debug, PartialEq)]
pub enum HeatFirePlan {
    Stop {
        frame: i32,
        view_skin: i32,
        /// `weapons.setLoop` cleared (`""`) on both stop paths.
        loop_sound: &'static str,
    },
    NoAmmo {
        frame: i32,
        view_skin: i32,
        /// `weapons.setLoop` cleared (`""`) on both stop paths.
        loop_sound: &'static str,
    },
    Fire {
        damage: f64,
        beam_kick: f64,
        beam_offset: Vec3,
        proj_offset: Vec3,
        /// `weapons.kick(context, zero, zero)`.
        kick_origin: [f64; 3],
        kick_angles: [f64; 3],
        /// `rerelease && hooks.lagCompensation.kind === "history"`: host
        /// wraps `fireHeatBeam` in `lagCompensation.begin`/`restore`.
        lag_begin: bool,
        flash: i32,
        frame_set: Option<i32>,
        classic_frame_increment: bool,
        /// Classic sets `viewModel` to `v_beamer2` inside `fire`
        /// (rerelease leaves it alone).
        view_model: Option<&'static str>,
        view_skin: Option<i32>,
        loop_sound: Option<&'static str>,
        powerup_sound: bool,
        attack_animation: bool,
        /// `weapons.playerNoise` (`"weapon"`).
        noise: bool,
    },
}

/// `chainfist`: classic traces `reach` with `mask` (host damages on a
/// can-take-damage head, else emits `q2:gunshot`); rerelease scans up to
/// `target_cap` actors (host applies `chainfist_pain_nibble` per hit).
/// `final_frame` is the rerelease settle/step or classic increment result.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainfistFirePlan {
    pub damage: f64,
    pub knock: f64,
    pub flags: i32,
    pub proj_offset: Vec3,
    pub kick_forward_scale: f64,
    pub kick_angles: [f64; 3],
    pub rerelease: bool,
    pub classic_reach: Option<f64>,
    pub classic_mask: Option<i32>,
    pub classic_lunge: Option<f64>,
    pub rerelease_cap: Option<usize>,
    pub final_frame: i32,
    pub attack_animation: bool,
    pub slice_sound: Option<&'static str>,
    /// `weapons.playerNoise` (`"weapon"`).
    pub noise: bool,
}

/// `fire` dispatch result.
#[derive(Clone, Debug, PartialEq)]
pub enum MissionPackFirePlan {
    Prox(ProxFirePlan),
    Ion(IonFirePlan),
    Phalanx(PhalanxFirePlan),
    Etf(EtfFirePlan),
    Tracker(TrackerFirePlan),
    Heat(HeatFirePlan),
    Chainfist(ChainfistFirePlan),
}

/// `fire` switch: unknown names (incl. `trap`/`tesla`) fail exactly as TS.
pub fn missionpack_fire_plan(
    name: &str,
    input: &MissionPackFireInputs,
    random: &mut dyn FnMut() -> f64,
) -> Result<MissionPackFirePlan, String> {
    match name {
        "proxlauncher" => Ok(MissionPackFirePlan::Prox(ProxFirePlan {
            multiplier: input.multiplier,
            speed: prox_fire(input.multiplier).1,
            proj_offset: [8.0, if input.rerelease { 0.0 } else { 8.0 }, -8.0],
            clamped_angles: input.rerelease,
            kick_forward_scale: -2.0,
            kick_angles: PROX_KICK_ANGLES,
            flash: prox_flash(input.rerelease),
            classic_frame_increment: !input.rerelease,
            noise: true,
        })),
        "ionripper" => {
            let (damage, speed, effects) = ion_fire(input.deathmatch, input.multiplier);
            Ok(MissionPackFirePlan::Ion(IonFirePlan {
                damage,
                speed,
                effects,
                aim_spread: ion_aim_spread(random()),
                proj_offset: [16.0, 7.0, -8.0],
                kick_forward_scale: -3.0,
                kick_angles: ION_KICK_ANGLES,
                kick_uses_spread_aim: !input.rerelease,
                flash: ION_FLASH,
                classic_frame_increment: !input.rerelease,
                noise: true,
            }))
        }
        "phalanx" => {
            let second = phalanx_second(input.frame);
            let (damage, speed, radius, radius_damage) =
                phalanx_fire(random(), input.multiplier, second);
            Ok(MissionPackFirePlan::Phalanx(PhalanxFirePlan {
                second,
                damage,
                speed,
                radius,
                radius_damage,
                yaw_offset: phalanx_angle_offset(second),
                proj_offset: [0.0, 8.0, -8.0],
                project_angles: input.rerelease,
                direction_from_project: input.rerelease,
                kick_forward_scale: -2.0,
                kick_angles: PHALANX_KICK_ANGLES,
                flash: if second {
                    if input.rerelease {
                        Some(PHALANX_FLASH_SECOND)
                    } else {
                        None
                    }
                } else {
                    Some(PHALANX_FLASH_FIRST)
                },
                consume_now: second,
                classic_frame_increment: !input.rerelease,
                noise: !second,
            }))
        }
        "etf_rifle" => Ok(MissionPackFirePlan::Etf(etf_fire_plan(
            input.frame,
            input.continues_attack,
            input.ammo,
            input.quantity,
            input.rerelease,
            input.multiplier,
            input.hand.as_str(),
            input.view_height,
            random,
        ))),
        "disintegrator" => {
            let (damage, speed) = tracker_fire(input.deathmatch, input.rerelease, input.multiplier);
            let (flash, silenced) = tracker_flash(input.rerelease, input.silenced);
            Ok(MissionPackFirePlan::Tracker(TrackerFirePlan {
                damage,
                speed,
                mask: tracker_mask(input.rerelease, input.players_collide),
                probe_length: TRACKER_PROBE_LENGTH,
                retry_box: TRACKER_RETRY_EXTENT,
                proj_offset: [24.0, 8.0, -8.0],
                kick_forward_scale: -2.0,
                kick_angles: TRACKER_KICK_ANGLES,
                lag_begin: input.rerelease && input.lag_history,
                muzzle_flash: flash,
                muzzle_silenced: silenced,
                consume_qty: input.quantity,
                consume_rerelease: input.rerelease,
                classic_frame_increment: !input.rerelease,
                noise: true,
            }))
        }
        "heatbeam" => Ok(MissionPackFirePlan::Heat(heat_fire_plan(input))),
        "chainfist" => Ok(MissionPackFirePlan::Chainfist(chainfist_fire_plan(input))),
        _ => Err(format!("No mission-pack fire callback for {name}")),
    }
}

/// `etf` arm with the rerelease frame toggle (`etf_rerelease_frame`).
pub fn etf_fire_plan(
    frame: i32,
    continues: bool,
    ammo: i32,
    quantity: i32,
    rerelease: bool,
    multiplier: f64,
    hand: &str,
    view_height: f64,
    random: &mut dyn FnMut() -> f64,
) -> EtfFirePlan {
    let mut frame = frame;
    if rerelease {
        if !continues {
            return EtfFirePlan::Stop { frame: 8 };
        }
        if let Some(next) = etf_rerelease_frame(frame, continues) {
            frame = next;
        }
    }
    if ammo < quantity {
        return EtfFirePlan::NoAmmo {
            frame: 8,
            kick_origin: ZERO_KICK,
            kick_angles: ZERO_KICK,
        };
    }
    let (kick_origin, kick_angles) = {
        let ox = etf_kick_component(random());
        let ax = etf_kick_component(random());
        let oy = etf_kick_component(random());
        let ay = etf_kick_component(random());
        let oz = etf_kick_component(random());
        let az = etf_kick_component(random());
        ([ox, oy, oz], [ax, ay, az])
    };
    let (damage, speed, kick) = etf_fire(multiplier, rerelease);
    EtfFirePlan::Fire {
        damage,
        speed,
        kick,
        kick_origin,
        kick_angles,
        side: if rerelease {
            0.0
        } else {
            etf_offset(frame, hand)
        },
        proj_offset: [15.0, if frame == 6 { 8.0 } else { 6.0 }, -8.0],
        classic_manual: !rerelease,
        classic_forward: ETF_CLASSIC_FORWARD,
        classic_up: ETF_CLASSIC_UP,
        classic_view_height: view_height,
        flash: if rerelease && frame == 7 {
            ETF_FLASH_RERELEASE_7
        } else {
            ETF_FLASH
        },
        powerup_sound: rerelease,
        consume_qty: quantity,
        consume_rerelease: rerelease,
        classic_frame_increment: !rerelease,
        noise: true,
    }
}

/// `heat` arm with the rerelease gate and classic increment.
pub fn heat_fire_plan(input: &MissionPackFireInputs) -> HeatFirePlan {
    if input.rerelease {
        match heat_rerelease_gate(input.continues_attack, input.ammo) {
            HeatGate::Stop => HeatFirePlan::Stop {
                frame: 13,
                view_skin: 0,
                loop_sound: "",
            },
            HeatGate::NoAmmo => HeatFirePlan::NoAmmo {
                frame: 13,
                view_skin: 0,
                loop_sound: "",
            },
            HeatGate::Continue => {
                let (damage, beam_kick) = heatbeam_fire(input.deathmatch, input.multiplier);
                HeatFirePlan::Fire {
                    damage,
                    beam_kick,
                    beam_offset: HEAT_LOCAL_OFFSET,
                    proj_offset: [7.0, 2.0, -3.0],
                    kick_origin: ZERO_KICK,
                    kick_angles: ZERO_KICK,
                    lag_begin: input.lag_history,
                    flash: HEAT_FLASH,
                    frame_set: Some(heat_rerelease_frame(input.frame)),
                    classic_frame_increment: false,
                    view_model: None,
                    view_skin: Some(1),
                    loop_sound: Some(HEAT_LOOP),
                    powerup_sound: true,
                    attack_animation: true,
                    noise: true,
                }
            }
        }
    } else {
        let (damage, beam_kick) = heatbeam_fire(input.deathmatch, input.multiplier);
        HeatFirePlan::Fire {
            damage,
            beam_kick,
            beam_offset: HEAT_LOCAL_OFFSET,
            proj_offset: [7.0, 2.0, -3.0],
            kick_origin: ZERO_KICK,
            kick_angles: ZERO_KICK,
            lag_begin: false,
            flash: HEAT_FLASH,
            frame_set: None,
            classic_frame_increment: true,
            view_model: Some(HEAT_CLASSIC_MODEL),
            view_skin: None,
            loop_sound: None,
            powerup_sound: false,
            attack_animation: true,
            noise: true,
        }
    }
}

/// `chainfist` arm (classic trace vs rerelease radial target scan).
pub fn chainfist_fire_plan(input: &MissionPackFireInputs) -> ChainfistFirePlan {
    if input.rerelease {
        let (damage, knock, flags) = chainfist_rerelease(input.deathmatch, input.multiplier);
        let final_frame = match chainfist_rerelease_settle(input.frame, input.continues_attack) {
            Some(settled) => settled,
            None => {
                let bumped = input.frame + 1;
                if input.continues_attack {
                    chainfist_rerelease_step(bumped, true)
                } else {
                    bumped
                }
            }
        };
        ChainfistFirePlan {
            damage,
            knock,
            flags,
            proj_offset: [0.0, 0.0, -4.0],
            kick_forward_scale: 0.0,
            kick_angles: ZERO_KICK,
            rerelease: true,
            classic_reach: None,
            classic_mask: None,
            classic_lunge: None,
            rerelease_cap: Some(CHAINFIST_TARGET_CAP),
            final_frame,
            attack_animation: true,
            slice_sound: Some(CHAINFIST_SLICE_SOUND),
            noise: true,
        }
    } else {
        let (damage, reach, knock, flags) = chainfist_classic(input.deathmatch, input.multiplier);
        ChainfistFirePlan {
            damage,
            knock,
            flags,
            proj_offset: [0.0, 8.0, -4.0],
            kick_forward_scale: -2.0,
            kick_angles: CHAINFIST_KICK_ANGLES,
            rerelease: false,
            classic_reach: Some(reach),
            classic_mask: Some(TRACKER_MASK_CLASSIC),
            classic_lunge: Some(CHAINFIST_LUNGE),
            rerelease_cap: None,
            final_frame: input.frame + 1,
            attack_animation: false,
            slice_sound: None,
            noise: true,
        }
    }
}

/// Pure think inputs (`Q2WeaponContext` subset `think` reads).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackThinkInputs {
    pub name: String,
    pub rerelease: bool,
    pub frame: i32,
    pub phase: String,
    pub firing: bool,
    pub ammo: i32,
    pub continues_attack: bool,
    pub hand_center: bool,
    pub holstered: bool,
}

/// Classic heatbeam think mutation (frame + viewmodel + loop).
#[derive(Clone, Debug, PartialEq)]
pub struct HeatThinkPlan {
    pub frame: i32,
    pub view_model: Option<&'static str>,
    pub view_model_clear: bool,
    pub loop_sound: &'static str,
}

/// One `think` mutation in TS order. The host applies in order;
/// `HolsteredReturn` checks the handoff after the generic and returns
/// before the post-generic steps. `SmokeEmit` is pre-evaluated (classic);
/// `SmokeCandidate`/`EtfPostCandidate`/`ChainfistPostCandidate` must be
/// evaluated after the generic advances the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum MissionPackThinkStep {
    TeslaViewModel(Option<&'static str>),
    Throw(ThrowDefinition),
    ChainfistPreFrame(i32),
    SmokeEmit { offset: Vec3 },
    SmokeCandidate { offset: Vec3 },
    SetLoop(&'static str),
    EtfPreFrame(i32),
    Heat(HeatThinkPlan),
    GenericRerelease,
    GenericClassic,
    HolsteredReturn,
    EtfPostCandidate,
    ChainfistPostCandidate,
}

/// `think` output steps (throw path replaces the generic wholesale).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackThinkPlan {
    pub steps: Vec<MissionPackThinkStep>,
}

/// `think` orchestration from the kernels above. Never errors: names
/// outside the packs run the bare generic like the base weapons.
/// `*Candidate` steps are host remainder: the host runs the named
/// kernel on the post-generic frame (e.g. `chainfist_classic_arm` then
/// `chainfist_redirect`, `etf_think_frame`, `chainfist_smoke_gate`).
pub fn missionpack_think_plan(
    name: &str,
    input: &MissionPackThinkInputs,
    random: &mut dyn FnMut() -> f64,
) -> MissionPackThinkPlan {
    let mut steps = Vec::new();
    let trap = name == "trap";
    let tesla = name == "tesla";
    if trap || tesla {
        if !trap && !input.rerelease {
            steps.push(MissionPackThinkStep::TeslaViewModel(
                tesla_classic_viewmodel(input.frame, trap, input.rerelease),
            ));
        }
        steps.push(MissionPackThinkStep::Throw(
            throw_definition(name, input.rerelease).expect("throw weapon"),
        ));
        return MissionPackThinkPlan { steps };
    }
    if input.rerelease {
        steps.push(MissionPackThinkStep::GenericRerelease);
        steps.push(MissionPackThinkStep::HolsteredReturn);
        if name == "chainfist" {
            steps.push(MissionPackThinkStep::SmokeCandidate {
                offset: CHAINFIST_SMOKE_OFFSET_RERELEASE,
            });
        }
        if name == "chainfist" {
            steps.push(MissionPackThinkStep::SetLoop(chainfist_loop(
                input.phase.as_str(),
            )));
        }
        return MissionPackThinkPlan { steps };
    }
    if name == "chainfist" {
        let snapped = chainfist_think_frame(input.frame);
        if snapped != input.frame {
            steps.push(MissionPackThinkStep::ChainfistPreFrame(snapped));
        }
        if chainfist_smoke_step(snapped, input.hand_center, random) {
            steps.push(MissionPackThinkStep::SmokeEmit {
                offset: CHAINFIST_SMOKE_OFFSET,
            });
        }
        steps.push(MissionPackThinkStep::SetLoop(chainfist_loop(
            input.phase.as_str(),
        )));
    }
    if name == "etf_rifle" {
        // Pre-generic etf only snaps empty firing to 8; the frame-8
        // re-arm lives post-generic (host `etf_think_frame` candidate).
        if input.firing && input.ammo <= 0 {
            steps.push(MissionPackThinkStep::EtfPreFrame(8));
        }
    }
    if name == "heatbeam" {
        let frame = heatbeam_think_frame(
            input.frame,
            input.firing,
            input.ammo,
            input.continues_attack,
        );
        let model = input.firing && input.ammo >= 2 && input.continues_attack;
        steps.push(MissionPackThinkStep::Heat(HeatThinkPlan {
            frame,
            view_model: if model {
                Some(HEAT_CLASSIC_MODEL)
            } else {
                None
            },
            view_model_clear: !model,
            loop_sound: if input.firing { HEAT_LOOP } else { "" },
        }));
    }
    steps.push(MissionPackThinkStep::GenericClassic);
    steps.push(MissionPackThinkStep::HolsteredReturn);
    if name == "etf_rifle" {
        steps.push(MissionPackThinkStep::EtfPostCandidate);
    }
    if name == "chainfist" {
        steps.push(MissionPackThinkStep::ChainfistPostCandidate);
    }
    MissionPackThinkPlan { steps }
}

/// Chainfist smoke gate with short-circuit draws (`floor(r*8) != 0` first).
fn chainfist_smoke_step(frame: i32, hand_center: bool, random: &mut dyn FnMut() -> f64) -> bool {
    let roll = (random() * 8.0).floor() as i32;
    let gate = if roll != 0 && !hand_center {
        random()
    } else {
        1.0
    };
    chainfist_smoke_gate(frame, roll, hand_center, gate)
}

/// Pure held/throw inputs (`throw` reads).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackThrowInputs {
    pub name: String,
    pub rerelease: bool,
    /// `state.grenadeTime - context.now`.
    pub timer: f64,
    /// Self health <= 0 (rerelease minimum-speed gate).
    pub dead: bool,
    pub multiplier: f64,
    pub held: bool,
    pub hand: String,
    pub ducked: bool,
    pub ammo: i32,
    /// `self.viewHeight` (classic tesla custom start up term).
    pub view_height: f64,
}

/// `throw` output: projectile bundle plus host writes (consume,
/// grenade-time, no-ammo, tesla animation).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackThrowPlan {
    pub name: String,
    pub trap: bool,
    pub speed: f64,
    pub damage: f64,
    /// `fireTrap`/`fireTesla` span/clamp flags for `project`.
    pub proj_offset: Vec3,
    pub clamped_angles: bool,
    /// Classic tesla computes start from body + side (ignores projection dir).
    pub classic_tesla_custom_start: bool,
    pub side_offset: f64,
    /// Classic tesla up term: `viewHeight - 22` (classic tesla only).
    pub classic_up_offset: Option<f64>,
    pub consume_qty: i32,
    pub consume_flag: bool,
    /// Rerelease: `state.grenadeTime = 0`.
    pub clear_grenade_time: bool,
    /// Classic: `state.grenadeTime = now + firingInterval(1)`.
    pub classic_grenade_interval: bool,
    pub classic_trap_no_ammo: bool,
    /// Classic tesla animation `(priority, first, last)`.
    pub animation: Option<(&'static str, i32, i32)>,
    /// `fireTrap` `timer` arg: rerelease 1, classic `timer`.
    pub trap_wait: Option<f64>,
    /// `fireTrap` radius 165.
    pub trap_radius: i32,
}

/// `held`/`throw` plan; `None` for non-thrown weapons (no `held` hook).
pub fn missionpack_throw_plan(
    name: &str,
    input: &MissionPackThrowInputs,
) -> Option<MissionPackThrowPlan> {
    let trap = name == "trap";
    if !trap && name != "tesla" {
        return None;
    }
    let damage = if trap {
        trap_damage(input.multiplier)
    } else {
        tesla_damage(input.multiplier)
    };
    if input.rerelease {
        let (speed, _) = throw_speed_rerelease(trap, input.timer, input.dead);
        Some(MissionPackThrowPlan {
            name: name.to_string(),
            trap,
            speed,
            damage,
            proj_offset: if trap {
                [8.0, 0.0, -8.0]
            } else {
                [0.0, 0.0, -22.0]
            },
            clamped_angles: true,
            classic_tesla_custom_start: false,
            side_offset: 0.0,
            classic_up_offset: None,
            consume_qty: 1,
            consume_flag: false,
            clear_grenade_time: true,
            classic_grenade_interval: false,
            classic_trap_no_ammo: false,
            animation: None,
            trap_wait: if trap { Some(1.0) } else { None },
            trap_radius: 165,
        })
    } else {
        let speed = throw_speed_classic(trap, input.timer);
        Some(MissionPackThrowPlan {
            name: name.to_string(),
            trap,
            speed,
            damage,
            proj_offset: [8.0, 8.0, -8.0],
            clamped_angles: false,
            classic_tesla_custom_start: !trap,
            side_offset: if trap {
                0.0
            } else {
                throw_side_offset(input.hand.as_str())
            },
            classic_up_offset: if trap {
                None
            } else {
                Some(input.view_height - TESLA_CLASSIC_UP_BASE)
            },
            consume_qty: 1,
            consume_flag: !trap,
            clear_grenade_time: false,
            classic_grenade_interval: true,
            classic_trap_no_ammo: throw_needs_no_ammo(trap, input.ammo, input.held),
            animation: if trap {
                None
            } else if input.ducked {
                Some(("attack", 159, 162))
            } else {
                Some(("reverse", 119, 112))
            },
            trap_wait: if trap { Some(input.timer) } else { None },
            trap_radius: 165,
        })
    }
}

/// Live `Q2MissionPackWeapons` facade (`missionpacks/weapons/player.ts`).
/// Stateless: every method is pure and returns a host-executable plan;
/// the `projectiles` constructor arg stays host-side (see plan docs).
pub struct Q2MissionPackWeapons;

impl Q2MissionPackWeapons {
    /// `register`.
    pub fn register<H: MissionPackWeaponsRegistryHost>(
        weapons: &mut H,
        pack: MissionPack,
        edition: Edition,
    ) -> Result<MissionPackRegistrationPlan, String> {
        register_missionpack_weapons_live(weapons, pack, edition)
    }

    /// `fire` switch.
    pub fn fire(
        name: &str,
        input: &MissionPackFireInputs,
        random: &mut dyn FnMut() -> f64,
    ) -> Result<MissionPackFirePlan, String> {
        missionpack_fire_plan(name, input, random)
    }

    /// `think`.
    pub fn think(
        name: &str,
        input: &MissionPackThinkInputs,
        random: &mut dyn FnMut() -> f64,
    ) -> MissionPackThinkPlan {
        missionpack_think_plan(name, input, random)
    }

    /// `held` (trap/tesla `throw`).
    pub fn held(name: &str, input: &MissionPackThrowInputs) -> Option<MissionPackThrowPlan> {
        missionpack_throw_plan(name, input)
    }
}
