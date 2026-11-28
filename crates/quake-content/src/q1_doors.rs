// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 doors, buttons, platforms. Port of the pure core of
//! `src/content/q1/foundation/movers.ts` (doors.qc/button.qc/plats.qc).
//! Live door decisions are pure kernels here; host sound/move wiring stays out.

/// Crusher spawnflag bits.
pub const DOOR_CRUSHER: i32 = 64;
pub const DOOR_CRUSHER_HACK: i32 = 128;
pub const DOOR_NONSOLID: i32 = 4096;

/// Door sound by sounds index and motion.
pub fn door_sound(sounds: i32, moving: bool) -> &'static str {
    match sounds {
        1 => {
            if moving {
                "doors/doormv1.wav"
            } else {
                "doors/drclos4.wav"
            }
        }
        2 => {
            if moving {
                "doors/hydro1.wav"
            } else {
                "doors/hydro2.wav"
            }
        }
        3 => {
            if moving {
                "doors/stndr1.wav"
            } else {
                "doors/stndr2.wav"
            }
        }
        4 => {
            if moving {
                "doors/ddoor1.wav"
            } else {
                "doors/ddoor2.wav"
            }
        }
        _ => "misc/null.wav",
    }
}

/// Door sound pair table: (moving, stop) by `sounds` value.
pub const DOOR_SOUND_PAIRS: [(&str, &str); 5] = [
    ("misc/null.wav", "misc/null.wav"),
    ("doors/doormv1.wav", "doors/drclos4.wav"),
    ("doors/hydro1.wav", "doors/hydro2.wav"),
    ("doors/stndr1.wav", "doors/stndr2.wav"),
    ("doors/ddoor1.wav", "doors/ddoor2.wav"),
];

/// Entity world type: authored field wins (1-3 -> 0-2), else the world type.
pub fn entity_world_type(has_authored: bool, authored: f64, world_type: f64) -> f64 {
    if has_authored && authored > 0.0 && authored <= 3.0 {
        authored - 1.0
    } else {
        world_type
    }
}

/// Key sound pair by world type.
pub fn key_sounds(world_type: i32) -> Option<(&'static str, &'static str)> {
    Some(match world_type {
        0 => ("doors/medtry.wav", "doors/meduse.wav"),
        1 => ("doors/runetry.wav", "doors/runeuse.wav"),
        2 => ("doors/basetry.wav", "doors/baseuse.wav"),
        _ => return None,
    })
}

/// Door spawn defaults: speed 100, wait 3, damage 2; spawnflags 24 forces -1.
pub fn door_defaults(spawnflags: i32, speed: f64, wait: f64, damage: f64) -> (f64, f64, f64) {
    let speed = if speed != 0.0 { speed } else { 100.0 };
    let wait = if spawnflags & 24 != 0 {
        -1.0
    } else if wait != 0.0 {
        wait
    } else {
        3.0
    };
    let damage = if damage != 0.0 { damage } else { 2.0 };
    (speed, wait, damage)
}

/// Door travel distance by edition: rerelease absolute-direction dot,
/// classic signed dot (abs).
pub fn door_distance(movedir: [f64; 3], size: [f64; 3], lip: f64, rerelease: bool) -> f64 {
    let dot = |v: [f64; 3]| v[0] * size[0] + v[1] * size[1] + v[2] * size[2];
    let distance = if rerelease {
        dot([movedir[0].abs(), movedir[1].abs(), movedir[2].abs()])
    } else {
        dot(movedir).abs()
    };
    let lip = if lip != 0.0 { lip } else { 8.0 };
    distance - lip
}

/// Door solids: sourceDoorKeys + flag 4096 -> none, else bsp.
pub fn door_solid(source_door_keys: bool, spawnflags: i32) -> &'static str {
    if source_door_keys && spawnflags & DOOR_NONSOLID != 0 {
        "none"
    } else {
        "bsp"
    }
}

/// Door spawnflag bits beyond the crusher/nonsolid pair above:
/// start-open (1), gold-key lock (8), silver-key lock (16), toggle (32).
pub const DOOR_START_OPEN: i32 = 1;
pub const DOOR_GOLD_KEY: i32 = 8;
pub const DOOR_SILVER_KEY: i32 = 16;
pub const DOOR_TOGGLE: i32 = 32;

/// Touch debounce seconds: door_touch re-arms after 2, door trigger after 1.
pub const DOOR_TOUCH_DEBOUNCE: f64 = 2.0;
pub const DOOR_TRIGGER_DEBOUNCE: f64 = 1.0;

/// Closing speed (doorDown): MG1/MG3 `speed2` wins when source door
/// keys are on and it is set, else the opening `speed`.
pub fn door_closing_speed(source_door_keys: bool, speed2: f64, speed: f64) -> f64 {
    if source_door_keys && speed2 != 0.0 {
        speed2
    } else {
        speed
    }
}

/// Auto-close gate shared by doorUp (from "top") and door_hit_top:
/// a non-negative wait on a non-toggle door schedules door_go_down
/// at ltime + wait.
pub fn door_schedules_close(wait: f64, spawnflags: i32) -> bool {
    wait >= 0.0 && spawnflags & DOOR_TOGGLE == 0
}

/// What doorUp does for the current state word ("bottom"/"down"/"up"/"top").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorUpAction {
    /// Already opening, or open with no auto-close to re-arm.
    Ignore,
    /// Open ("top"): push the scheduled close out to ltime + wait.
    RescheduleClose,
    /// Start opening toward pos2 (also fires use-targets).
    GoUp,
}

/// doorUp decision: "up" ignores, "top" only re-arms the close,
/// anything else opens.
pub fn door_up_action(state: &str, wait: f64, spawnflags: i32) -> DoorUpAction {
    match state {
        "up" => DoorUpAction::Ignore,
        "top" => {
            if door_schedules_close(wait, spawnflags) {
                DoorUpAction::RescheduleClose
            } else {
                DoorUpAction::Ignore
            }
        }
        _ => DoorUpAction::GoUp,
    }
}

/// doorUse toggle decision, taken on the group master: a toggle door
/// (flag 32) that is opening or open closes instead of opening.
pub fn door_use_goes_down(spawnflags: i32, state: &str) -> bool {
    spawnflags & DOOR_TOGGLE != 0 && (state == "up" || state == "top")
}

/// Authored `movedir` travel (authoredMoveDirection): only with
/// source door keys, an authored field, and a non-zero vector.
pub fn authored_move_direction(
    source_door_keys: bool,
    has_movedir: bool,
    movedir: [f64; 3],
) -> Option<[f64; 3]> {
    if source_door_keys && has_movedir && movedir != [0.0, 0.0, 0.0] {
        Some(movedir)
    } else {
        None
    }
}

/// Open position (pos2): an authored movedir is the whole travel,
/// else closed + movedir * travel where travel is `door_distance`
/// (distance minus lip). Buttons share this with lip 4.
pub fn door_target(
    origin: [f64; 3],
    movedir: [f64; 3],
    travel: f64,
    authored: Option<[f64; 3]>,
) -> [f64; 3] {
    let offset = authored.unwrap_or([
        movedir[0] * travel,
        movedir[1] * travel,
        movedir[2] * travel,
    ]);
    [
        origin[0] + offset[0],
        origin[1] + offset[1],
        origin[2] + offset[2],
    ]
}

/// Start-open doors (flag 1) swap pos1/pos2 and spawn at the new
/// pos1; returns (pos1, pos2) after the swap decision.
pub fn door_open_positions(
    pos1: [f64; 3],
    pos2: [f64; 3],
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    if spawnflags & DOOR_START_OPEN != 0 {
        (pos2, pos1)
    } else {
        (pos1, pos2)
    }
}

/// Key a door or button is locked with (lockKey).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockKey {
    Gold,
    Silver,
}

/// Lock key by spawnflags: gold (8) is checked before silver (16).
/// door_use checks the group master, door_touch the touched door.
pub fn lock_key(spawnflags: i32) -> Option<LockKey> {
    if spawnflags & DOOR_GOLD_KEY != 0 {
        Some(LockKey::Gold)
    } else if spawnflags & DOOR_SILVER_KEY != 0 {
        Some(LockKey::Silver)
    } else {
        None
    }
}

/// Inventory item id of a lock key.
pub fn lock_key_id(key: LockKey) -> &'static str {
    match key {
        LockKey::Gold => "q1:key/gold",
        LockKey::Silver => "q1:key/silver",
    }
}

/// Locked "try" sound by resolved world type (keyMessage). Unlike
/// the spawn precache list in `key_sounds`, any world type other
/// than rune (1) or base (2) falls back to medieval.
pub fn key_try_sound(world_type: i32) -> &'static str {
    match world_type {
        2 => "doors/basetry.wav",
        1 => "doors/runetry.wav",
        _ => "doors/medtry.wav",
    }
}

/// Key "use" sound by resolved world type (keyUseSound, played on
/// the item channel). Same medieval fallback as `key_try_sound`.
pub fn key_use_sound(world_type: i32) -> &'static str {
    match world_type {
        2 => "doors/baseuse.wav",
        1 => "doors/runeuse.wav",
        _ => "doors/meduse.wav",
    }
}

/// "You need the ... key" message id (keyMessage):
/// `$qc_need_{gold|silver}_{keycard|runekey|key}` by resolved
/// world type (resolve with `entity_world_type` first).
pub fn key_need_message(key: LockKey, world_type: i32) -> String {
    let color = match key {
        LockKey::Gold => "gold",
        LockKey::Silver => "silver",
    };
    let noun = match world_type {
        2 => "keycard",
        1 => "runekey",
        _ => "key",
    };
    format!("$qc_need_{color}_{noun}")
}

/// Next door in the link ring (door_touch unlock clears touch on
/// the touched door and this one only). `index` is the touched
/// door's ring position; an empty ring yields 0 and has no next.
pub fn door_touch_next_index(index: usize, ring_len: usize) -> usize {
    (index + 1) % ring_len.max(1)
}

/// What door_blocked does after dealing crush damage (damage is
/// dealt in every case).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorBlockedAction {
    /// Source crusher (flag 64 with source door keys): keep crushing.
    StayCrushing,
    /// Was closing ("down"): reverse by opening.
    ReverseUp,
    /// Was not closing: reverse by closing.
    ReverseDown,
    /// Negative wait: no reversal.
    NoReverse,
}

/// door_blocked decision: crusher doors never reverse, otherwise a
/// non-negative wait reverses away from the current motion.
pub fn door_blocked_action(
    source_door_keys: bool,
    spawnflags: i32,
    wait: f64,
    state: &str,
) -> DoorBlockedAction {
    if source_door_keys && spawnflags & DOOR_CRUSHER != 0 {
        return DoorBlockedAction::StayCrushing;
    }
    if wait < 0.0 {
        return DoorBlockedAction::NoReverse;
    }
    if state == "down" {
        DoorBlockedAction::ReverseUp
    } else {
        DoorBlockedAction::ReverseDown
    }
}

// ---------------------------------------------------------------------------
// Buttons, secret doors, platforms, and door linking: the spawn and
// callback decisions of `movers.ts` beyond the door kernels above. Pure
// kernels only — the host owns entity/trigger wiring, movement, and sound
// playback. Button/secret sound tables live in `crate::q1_movers2`;
// trigger expansion constants in `crate::q1_movers`.

/// Movedir for door/button spawn: the authored travel vector wins,
/// else the angles-derived direction (sentinels resolved by
/// `crate::q1_vectors`).
pub fn spawn_move_direction(
    authored: Option<[f64; 3]>,
    hint: crate::q1_vectors::MoveHint,
    forward: [f64; 3],
) -> [f64; 3] {
    authored.unwrap_or_else(|| crate::q1_vectors::move_direction(hint, forward))
}

/// Button spawn defaults: speed 40, wait 1 (no oneshot forcing, unlike
/// doors). Constants live in `crate::q1_movers2`.
pub fn button_defaults(speed: f64, wait: f64) -> (f64, f64) {
    let speed = if speed != 0.0 {
        speed
    } else {
        crate::q1_movers2::BUTTON_SPEED as f64
    };
    let wait = if wait != 0.0 {
        wait
    } else {
        crate::q1_movers2::BUTTON_WAIT
    };
    (speed, wait)
}

/// Button travel (buttons.qc `lip || 4`): like `door_distance` but an
/// unset lip defaults to 4 instead of 8.
pub fn button_distance(movedir: [f64; 3], size: [f64; 3], lip: f64, rerelease: bool) -> f64 {
    let lip = if lip != 0.0 {
        lip
    } else {
        crate::q1_movers2::BUTTON_LIP
    };
    door_distance(movedir, size, lip, rerelease)
}

/// Button fire sound (buttonFire): the `sounds` table entry, falling
/// back to the first sound for out-of-range indices.
pub fn button_fire_sound(sounds: i32) -> &'static str {
    if sounds >= 0 {
        if let Some(sound) = crate::q1_movers2::button_sound(sounds as usize) {
            return sound;
        }
    }
    "buttons/airbut1.wav"
}

/// buttonFire gate: a button that is opening ("up") or open ("top")
/// ignores further fires.
pub fn button_fire_allowed(state: &str) -> bool {
    state != "up" && state != "top"
}

/// Lock key for `buttonTouch`: unlike `doorTouch`, a button only
/// checks keys when source door keys are on (MG1/MG3); otherwise it
/// fires unlocked.
pub fn button_touch_lock_key(source_door_keys: bool, spawnflags: i32) -> Option<LockKey> {
    if source_door_keys {
        lock_key(spawnflags)
    } else {
        None
    }
}

/// `button_wait` re-arms the return stroke at ltime + wait whenever
/// the wait is non-negative (no toggle exemption, unlike doors).
pub fn button_wait_schedules_return(wait: f64) -> bool {
    wait >= 0.0
}

/// button_return re-enables damage only on damageable buttons
/// (maxHealth > 0); the button frame goes 1 (top) then 0 (down).
pub fn button_return_damageable(max_health: f64) -> bool {
    max_health > 0.0
}

/// Secret door sound (secretSound): latch-style doors (sounds 1) winch
/// and close differently; air doors (2) and everything else differ.
pub fn secret_sound(sounds: i32, moving: bool) -> &'static str {
    let set = crate::q1_movers2::secret_sounds(sounds);
    if moving {
        set[if sounds == 1 { 1 } else { 0 }].unwrap_or("doors/basesec1.wav")
    } else {
        set[if sounds == 1 { 2 } else { 1 }].unwrap_or("doors/basesec2.wav")
    }
}

/// Secret fire lead sound: latch doors click ("latch2") before the
/// moving sound; all others start with the closing sound.
pub fn secret_start_sound(sounds: i32) -> &'static str {
    if sounds == 1 {
        "doors/latch2.wav"
    } else {
        secret_sound(sounds, false)
    }
}

/// Secret door constants: fixed speed 50, health 10000, and the 1 second
/// pause between the move1/move5 pulses.
pub const SECRET_SPEED: f64 = 50.0;
pub const SECRET_HEALTH: f64 = 10000.0;
pub const SECRET_MOVE_DELAY: f64 = 1.0;
/// fd_secret_blocked re-arm time.
pub const SECRET_BLOCKED_DEBOUNCE: f64 = 0.5;

/// Secret door spawn defaults: wait 5, damage 2, sounds 3 (base config
/// when 0). Speed and health are fixed constants above.
pub fn secret_defaults(wait: f64, damage: f64, sounds: i32) -> (f64, f64, i32) {
    let wait = if wait != 0.0 { wait } else { 5.0 };
    let damage = if damage != 0.0 { damage } else { 2.0 };
    let sounds = if sounds != 0 { sounds } else { 3 };
    (wait, damage, sounds)
}

/// A secret door stays shootable once opened only when it is unnamed
/// or flagged 16 (secretShootable).
pub fn secret_shootable(targetname_empty: bool, spawnflags: i32) -> bool {
    targetname_empty || spawnflags & DOOR_SILVER_KEY != 0
}

/// secretFire gate: only a closed door with no move in flight fires.
pub fn secret_fire_allowed(state: &str, has_move: bool) -> bool {
    state == "bottom" && !has_move
}

/// `fd_secret_move3` closes again at ltime + wait unless the door is
/// flagged "no close" (spawnflag 1).
pub fn secret_move3_schedules_move4(spawnflags: i32) -> bool {
    spawnflags & DOOR_START_OPEN == 0
}

/// Secret open path (fd_secret): dest1 is pos1 pushed sideways along the
/// spawn basis (up when flag 4, else right — mirrored when flag 2 is
/// clear), dest2 is dest1 along the forward axis. `t_width`/`t_length`
/// override the bounds projections when set.
#[allow(clippy::too_many_arguments)]
pub fn secret_dest(
    pos1: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    forward: [f64; 3],
    spawnflags: i32,
    t_width: f64,
    t_length: f64,
    size: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let dot = |v: [f64; 3]| v[0] * size[0] + v[1] * size[1] + v[2] * size[2];
    let width = if t_width != 0.0 {
        t_width
    } else {
        dot(if spawnflags & 4 != 0 { up } else { right }).abs()
    };
    let distance = if t_length != 0.0 {
        t_length
    } else {
        dot(forward).abs()
    };
    let direction = if spawnflags & 4 != 0 {
        [up[0] * -width, up[1] * -width, up[2] * -width]
    } else {
        let mirror = 1.0 - if spawnflags & 2 != 0 { 2.0 } else { 0.0 };
        [
            right[0] * width * mirror,
            right[1] * width * mirror,
            right[2] * width * mirror,
        ]
    };
    let dest1 = [
        pos1[0] + direction[0],
        pos1[1] + direction[1],
        pos1[2] + direction[2],
    ];
    let dest2 = [
        dest1[0] + forward[0] * distance,
        dest1[1] + forward[1] * distance,
        dest1[2] + forward[2] * distance,
    ];
    (dest1, dest2)
}

/// Platform sound (platSound).
pub fn plat_sound(sounds: i32, moving: bool) -> &'static str {
    if sounds == 1 {
        if moving {
            "plats/plat1.wav"
        } else {
            "plats/plat2.wav"
        }
    } else if moving {
        "plats/medplat1.wav"
    } else {
        "plats/medplat2.wav"
    }
}

/// Platform constants: default speed 150, crush damage 1, plat_hit_top
/// auto-close after 3 seconds, center-touch re-arm after 1 second.
pub const PLAT_SPEED: f64 = 150.0;
pub const PLAT_CRUSH_DAMAGE: f64 = 1.0;
pub const PLAT_TOP_WAIT: f64 = 3.0;
pub const PLAT_TOUCH_WAIT: f64 = 1.0;

/// Platform speed (plats.qc `speed ||= 150`).
pub fn plat_speed(speed: f64) -> f64 {
    if speed != 0.0 {
        speed
    } else {
        PLAT_SPEED
    }
}

/// Platform lower position (pos2): straight down from the spawn origin
/// by the authored `height`, else the body depth minus 8.
pub fn plat_target(origin: [f64; 3], height: f64, size_z: f64) -> [f64; 3] {
    let drop = if height != 0.0 { height } else { size_z - 8.0 };
    [origin[0], origin[1], origin[2] - drop]
}

/// Plat is activated when it has no targetname; the use callback fires
/// platDown only on the first activation.
pub fn plat_activated(targetname_empty: bool) -> bool {
    targetname_empty
}

/// Plat spawn state: activated plats start "bottom" sitting at pos2,
/// named plats start "up". The flag marks the start-at-pos2 case.
pub fn plat_start_state(activated: bool) -> (&'static str, bool) {
    if activated {
        ("bottom", true)
    } else {
        ("up", false)
    }
}

/// plat_use gate: an already activated plat ignores the use.
pub fn plat_use_activates(activated: bool) -> bool {
    !activated
}

/// What plat_center_touch does for the platform state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatTouchAction {
    /// At "bottom": rise (platUp).
    GoUp,
    /// At "top": schedule platDown at ltime + 1.
    ScheduleDown1s,
    /// Any other state: ignore.
    Ignore,
}

/// plat_center_touch decision by platform state.
pub fn plat_center_touch_action(state: &str) -> PlatTouchAction {
    match state {
        "bottom" => PlatTouchAction::GoUp,
        "top" => PlatTouchAction::ScheduleDown1s,
        _ => PlatTouchAction::Ignore,
    }
}

/// What plat_crush does after dealing crush damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatCrushAction {
    /// Was rising ("up"): reverse by going down.
    GoDown,
    /// Any other state: reverse by going up.
    GoUp,
}

/// plat_crush decision: a platform that is going up reverses down,
/// anything else reverses up.
pub fn plat_crush_action(state: &str) -> PlatCrushAction {
    if state == "up" {
        PlatCrushAction::GoDown
    } else {
        PlatCrushAction::GoUp
    }
}

/// Platform trigger (plat_center_touch) bounds: the body shrunk by 25 in
/// x/y, raised by up to 8 in z, then capped to the 8-tall band above the
/// lower position; narrow bodies get a 1-wide center strip. Returns
/// (min, max).
pub fn plat_trigger_bounds(
    bmin: [f64; 3],
    bmax: [f64; 3],
    pos1: [f64; 3],
    pos2: [f64; 3],
    spawnflags: i32,
    size: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let mut min = [bmin[0] + 25.0, bmin[1] + 25.0, bmin[2]];
    let mut max = [bmax[0] - 25.0, bmax[1] - 25.0, bmax[2] + 8.0];
    min[2] = max[2] - (pos1[2] - pos2[2] + 8.0);
    if spawnflags & DOOR_START_OPEN != 0 {
        max[2] = min[2] + 8.0;
    }
    if size[0] <= 50.0 {
        min[0] = (bmin[0] + bmax[0]) / 2.0;
        max[0] = min[0] + 1.0;
    }
    if size[1] <= 50.0 {
        min[1] = (bmin[1] + bmax[1]) / 2.0;
        max[1] = min[1] + 1.0;
    }
    (min, max)
}

/// doorDown restores full health and damageability on damaging doors
/// (maxHealth > 0) before closing.
pub fn door_down_damageable(max_health: f64) -> bool {
    max_health > 0.0
}

/// linkDoors trigger gate: an untargeted, keyless, undamaged,
/// single-door group (spawnflags 4/8/16 clear, maxHealth <= 0, empty
/// targetname) gets a door_trigger bound to the master.
pub fn door_link_needs_trigger(spawnflags: i32, max_health: f64, targetname_empty: bool) -> bool {
    spawnflags & (4 | DOOR_GOLD_KEY | DOOR_SILVER_KEY) == 0 && max_health <= 0.0 && targetname_empty
}

/// linkDoors trigger bounds: group bounds expanded by (60, 60, 8).
/// Expansion constants live in `crate::q1_movers`.
pub fn door_trigger_bounds(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let xy = crate::q1_movers::TRIGGER_EXPAND_XY;
    let z = crate::q1_movers::TRIGGER_EXPAND_Z;
    (
        [min[0] - xy, min[1] - xy, min[2] - z],
        [max[0] + xy, max[1] + xy, max[2] + z],
    )
}

/// Named callbacks registered by `registerMoverCallbacks`, in
/// registration order (SUB_CalcMoveDone first, platform callbacks last).
/// Entity wiring of these names is owned by the host.
pub const MOVER_CALLBACKS: [&str; 31] = [
    "SUB_CalcMoveDone",
    "door_go_down",
    "door_hit_bottom",
    "door_hit_top",
    "door_use",
    "door_blocked",
    "door_killed",
    "door_touch",
    "door_trigger_touch",
    "button_use",
    "button_touch",
    "button_killed",
    "button_wait",
    "button_return",
    "button_done",
    "fd_secret_use",
    "fd_secret_move1",
    "fd_secret_move2",
    "fd_secret_move3",
    "fd_secret_move4",
    "fd_secret_move5",
    "fd_secret_move6",
    "fd_secret_done",
    "fd_secret_blocked",
    "fd_secret_touch",
    "plat_go_down",
    "plat_hit_bottom",
    "plat_hit_top",
    "plat_crush",
    "plat_use",
    "plat_center_touch",
];

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn secret_first_left_moves_negative_right_and_sound_pairs_match_order() {
        assert_eq!(
            DOOR_SOUND_PAIRS[1],
            ("doors/doormv1.wav", "doors/drclos4.wav")
        );
        assert_eq!(
            crate::q1_movers::DOOR_SOUNDS[1],
            ("doors/doormv1.wav", "doors/drclos4.wav")
        );
        let (dest1, _dest2) = secret_dest(
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            2,
            0.0,
            0.0,
            [64.0, 32.0, 64.0],
        );
        assert_eq!(dest1, [0.0, -32.0, 0.0]);
    }
}
