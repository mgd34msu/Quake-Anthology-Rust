// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon boss kernels. Pure core of
//! `src/content/q1/addons/monsters/bosses/szombie.ts`, `orb.ts`.

/// Szombie health.
pub const SZOMBIE_HEALTH: usize = 60;
/// Szombie spawn selection index: floor(rand*(count-1)+0.5).
pub fn szombie_spawn_index(rand: f64, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    (rand * (count - 1) as f64 + 0.5).floor() as usize
}
/// Szombie melee damage.
pub const SZOMBIE_DAMAGE: usize = 10;
/// Orb health.
pub const ORB_HEALTH: usize = 300;
/// Orb pain scale: rand*200 > damage skips.
pub const ORB_PAIN_SCALE: f64 = 200.0;
/// Orb ranged chance ladder.
pub fn orb_ranged_chance(range: usize) -> f64 {
    match range {
        0 => 0.9,
        1 => 0.6,
        2 => 0.2,
        _ => 0.0,
    }
}
/// Orb ammo nails: 1 + floor(rand*3+0.5).
pub fn orb_nails(rand: f64) -> i32 {
    1 + (rand * 3.0 + 0.5).floor() as i32
}
/// Orb spike speed ladder.
pub fn orb_spike_speed(skill: i32) -> f64 {
    if skill > 2 {
        500.0
    } else if skill > 0 {
        450.0
    } else {
        400.0
    }
}
/// Orb spike count: 4 + floor(rand*2+0.5).
pub fn orb_spike_count(rand: f64) -> i32 {
    4 + (rand * 2.0 + 0.5).floor() as i32
}
/// Orb missile damage.
pub const ORB_DAMAGE: usize = 18;
/// Orb waitmin: now + 15 + rand*10.
pub fn orb_waitmin(now: f64, rand: f64) -> f64 {
    now + 15.0 + rand * 10.0
}
/// Orb drift z velocity: 150 + 150*rand.
pub fn orb_drift_z(rand: f64) -> f64 {
    150.0 + 150.0 * rand
}

// ---- Vector helpers (TS `normalize` maps the zero vector to itself) ----

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn vnorm(a: [f64; 3]) -> [f64; 3] {
    let magnitude = vlen(a);
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, 1.0 / magnitude)
    }
}

// ---- Szombie live remainder (`bosses/szombie.ts`) ----

/// Szombie bounds (`spec.bounds`).
pub const SZOMBIE_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Szombie bounds (`spec.bounds`).
pub const SZOMBIE_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Szombie model set at spawn.
pub const SZOMBIE_MODEL: &str = "progs/zombie.mdl";
/// Szombie `combat_style` source word set at spawn.
pub const SZOMBIE_COMBAT_STYLE: f64 = 2.0;
/// Szombie `inPain` value at spawn (cleared by `szombie_run1`).
pub const SZOMBIE_SPAWN_IN_PAIN: i32 = 2;
/// Szombie model frame at spawn.
pub const SZOMBIE_SPAWN_FRAME: usize = 174;
/// Szombie spawn `delay(2)` before the rise sequence runs.
pub const SZOMBIE_SPAWN_DELAY: f64 = 2.0;
/// Szombie population cap: `spawnShubZombie` returns null above it.
pub const SZOMBIE_SPAWN_CAP: usize = 32;
/// `info_szombie_spawn` initial `wait` (eligible, since wait != 0).
pub const SZOMBIE_SPAWN_INITIAL_WAIT: f64 = -1.0;
/// Spawn blocked when the live szombie count exceeds the cap (> 32).
pub fn szombie_spawn_blocked(existing: usize) -> bool {
    existing > SZOMBIE_SPAWN_CAP
}
/// Spawn point eligible when `wait !== 0 && wait < time`.
pub fn szombie_spawn_eligible(wait: f64, now: f64) -> bool {
    wait != 0.0 && wait < now
}
/// Cooldown stamped on the chosen spawn point: `time + 8`.
pub fn szombie_spawn_wait_until(now: f64) -> f64 {
    now + 8.0
}
/// Szombie `spec.species`.
pub const SZOMBIE_SPEC_SPECIES: &str = "zombie";
/// Szombie `spec.classnames[0]` (also the spawn + `die` classname).
pub const SZOMBIE_CLASSNAME: &str = "monster_szombie";
/// Szombie `spec.model` (low-level model name; spawn uses `SZOMBIE_MODEL`).
pub const SZOMBIE_SPEC_MODEL: &str = "zombie";
/// Szombie `spec.gibHealth` (`-Infinity`: never gibs by overkill).
pub const SZOMBIE_SPEC_GIB_HEALTH: f64 = f64::NEG_INFINITY;
/// Szombie `spec.stand` frame.
pub const SZOMBIE_SPEC_STAND: &str = "szombie_stand1";
/// Szombie `spec.walk` frame.
pub const SZOMBIE_SPEC_WALK: &str = "szombie_walk1";
/// Szombie `spec.run` frame.
pub const SZOMBIE_SPEC_RUN: &str = "szombie_run1";
/// Szombie `spec.sight` (no sight sound).
pub const SZOMBIE_SPEC_SIGHT: &str = "";
/// Szombie `spec.missile` (none: grenade throws are frame actions, not a missile spec).
pub const SZOMBIE_SPEC_MISSILE: Option<&str> = None;
/// Szombie `spec.melee`.
pub const SZOMBIE_SPEC_MELEE: bool = true;
/// Szombie `spec.movement`.
pub const SZOMBIE_SPEC_MOVEMENT: &str = "walk";
/// Szombie `spawn` solid (insubstantial until the rise completes).
pub const SZOMBIE_SPAWN_SOLID: &str = "none";
/// Szombie `spawn` floor movement.
pub const SZOMBIE_SPAWN_MOVEMENT: &str = "step";
/// Szombie `spawn` `view_ofs` (`0 0 25`).
pub const SZOMBIE_VIEW_OFS: [f64; 3] = [0.0, 0.0, 25.0];
/// Szombie `spawn` team trait passed to `setTraits`.
pub const SZOMBIE_TEAM: &str = "q1:monsters";
/// Szombie `spawn` `movementFlags |= 32` (monster counted-death flag).
pub const SZOMBIE_MOVEMENT_FLAG: i64 = 32;
/// Szombie `spawn` `yawSpeed ||= 20`.
pub const SZOMBIE_YAW_SPEED: f64 = 20.0;
/// Szombie `spawn` `pain` callback key (`${prefix}:monster_pain`).
pub const SZOMBIE_PAIN_CALLBACK: &str = "mg3:szombie:monster_pain";
/// Szombie `spawn` `die` callback key (`${prefix}:monster_die`).
pub const SZOMBIE_DIE_CALLBACK: &str = "mg3:szombie:monster_die";
/// Szombie `spawn` initial current frame (`szombie_paine10`).
pub const SZOMBIE_SPAWN_CURRENT_FRAME: &str = "szombie_paine10";
/// Szombie `spawn` initial next frame (`szombie_paine11`).
pub const SZOMBIE_SPAWN_NEXT_FRAME: &str = "szombie_paine11";
/// Szombie `szombie_run1` `inPain` reset (`0`, clearing `SZOMBIE_SPAWN_IN_PAIN`).
pub const SZOMBIE_RUN_IN_PAIN: i32 = 0;
/// `play` name mapping: `zombie_*` rewrites to `szombie_*`, else verbatim.
pub fn szombie_play_name(name: &str) -> String {
    match name.strip_prefix("zombie_") {
        Some(rest) => format!("szombie_{rest}"),
        None => name.to_string(),
    }
}
/// `meleeAttack` thirds: <0.3 atta, <0.6 attb, else attc.
pub fn szombie_melee_frame(rand: f64) -> &'static str {
    if rand < 0.3 {
        "szombie_atta1"
    } else if rand < 0.6 {
        "szombie_attb1"
    } else {
        "szombie_attc1"
    }
}
/// Gib models thrown by `die`.
pub const SZOMBIE_GIB_MODELS: [&str; 3] = ["gib1", "gib2", "gib3"];
/// `die` counted-death gate: a second `die` is a no-op (TS returns early
/// when `countedDeath` is set).
pub fn szombie_die_proceeds(counted_death: bool) -> bool {
    !counted_death
}
/// `die` sound.
pub const SZOMBIE_SOUND_GIB: &str = "zombie/z_gib.wav";
/// Idle-sound chance on `szombie_walk19` / first roll of `szombie_run18`.
pub fn szombie_idle_sound(rand: f64) -> bool {
    rand < 0.2
}
/// Second, independent `szombie_run18` roll (`zombie/z_idle1.wav`).
pub fn szombie_run18_idle1_sound(rand: f64) -> bool {
    rand > 0.8
}
/// Grenade throw offsets by attack frame action (prefix optional).
/// Single source of truth: delegates to `szombie_frame_action`.
pub fn szombie_grenade_offset(action: &str) -> Option<[f64; 3]> {
    if let SzombieFrameAction::FaceGrenade { offset } = szombie_frame_action(action) {
        Some(offset)
    } else {
        None
    }
}
/// Grenade base kind passed to `game.create` (before `missile.classname = ""`).
pub const SZOMBIE_GRENADE_KIND: &str = "szombie_grenade";
/// Grenade `movement` (bounce projectile).
pub const SZOMBIE_GRENADE_MOVEMENT: &str = "bounce";
/// Grenade `solid` for `setBody`.
pub const SZOMBIE_GRENADE_SOLID: &str = "bbox";
/// Grenade `touch` callback key (`${prefix}:grenade_touch`).
pub const SZOMBIE_GRENADE_TOUCH: &str = "mg3:szombie:grenade_touch";
/// Grenade `SUB_Remove` fuse action (also the post-miss touch).
pub const SZOMBIE_SUB_REMOVE: &str = "SUB_Remove";
/// Grenade fire sound (`z_shot1.wav`, channel `weapon`).
pub const SZOMBIE_SOUND_SHOT: &str = "zombie/z_shot1.wav";
/// Idle sound (`szombie_walk19` / `szombie_run18` / `szombie_paine12`, channel `voice`).
pub const SZOMBIE_SOUND_IDLE: &str = "zombie/z_idle.wav";
/// Second `szombie_run18` idle sound (`z_idle1.wav`, channel `voice`).
pub const SZOMBIE_SOUND_IDLE1: &str = "zombie/z_idle1.wav";
/// Pain sound (`szombie_paina1` / `szombie_paine1`, default channel).
pub const SZOMBIE_SOUND_PAIN: &str = "zombie/z_pain.wav";
/// Pain sound (`szombie_painb1`, `z_pain1.wav`, default channel).
pub const SZOMBIE_SOUND_PAIN1: &str = "zombie/z_pain1.wav";
/// Fall sound (`szombie_painb9` / `szombie_paine10`, channel `body`).
pub const SZOMBIE_SOUND_FALL: &str = "zombie/z_fall.wav";
/// Grenade hit sound (`grenade_touch`, channel `weapon`).
pub const SZOMBIE_SOUND_HIT: &str = "zombie/z_hit.wav";
/// Grenade miss sound (`grenade_touch`, channel `weapon`).
pub const SZOMBIE_SOUND_MISS: &str = "zombie/z_miss.wav";
/// Sound channel for the idle rolls (`walk19` / `run18` / `paine12`).
pub const SZOMBIE_CHANNEL_VOICE: &str = "voice";
/// Sound channel for the fall sounds (`painb9` / `paine10`).
pub const SZOMBIE_CHANNEL_BODY: &str = "body";
/// Sound channel for the grenade fire/hit/miss sounds.
pub const SZOMBIE_CHANNEL_WEAPON: &str = "weapon";
/// `szombie_paine12` rise check: `walkMove(actor, 0, 0)`.
pub const SZOMBIE_PAIN_E12_WALKMOVE: [f64; 2] = [0.0, 0.0];
/// `szombie_paine12` rise solid when the walk succeeds (`slidebox`).
pub const SZOMBIE_RISE_SOLID: &str = "slidebox";
/// Grenade speed before the z replacement.
pub const SZOMBIE_GRENADE_SPEED: f64 = 600.0;
/// Grenade z velocity: TS spreads the scaled velocity then overwrites z.
pub const SZOMBIE_GRENADE_Z: f64 = 200.0;
/// Grenade angular velocity.
pub const SZOMBIE_GRENADE_ANGULAR: [f64; 3] = [3000.0, 1000.0, 2000.0];
/// Grenade `SUB_Remove` fuse.
pub const SZOMBIE_GRENADE_FUSE: f64 = 2.5;
/// Grenade model.
pub const SZOMBIE_GRENADE_MODEL: &str = "progs/zom_gib.mdl";
/// Grenade muzzle: origin + forward*x + right*y + up*(z-24). TS reads
/// `game.basis` before `makeVectors(angles)`, so pass that basis.
pub fn szombie_grenade_muzzle(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    offset: [f64; 3],
) -> [f64; 3] {
    vadd(
        vadd(
            vadd(origin, vscale(forward, offset[0])),
            vscale(right, offset[1]),
        ),
        vscale(up, offset[2] - 24.0),
    )
}
/// Grenade velocity: normalize(target-muzzle)*600 with z replaced by 200
/// (TS `{ ...velocity, z: 200 }`, not added). Missing target is ZERO.
pub fn szombie_grenade_velocity(target: [f64; 3], muzzle: [f64; 3]) -> [f64; 3] {
    let scaled = vscale(vnorm(vsub(target, muzzle)), SZOMBIE_GRENADE_SPEED);
    [scaled[0], scaled[1], SZOMBIE_GRENADE_Z]
}
/// `szombie_paine11` extra delay: `nextThink - time + 5`.
pub fn szombie_paine11_delay(next_think: f64, now: f64) -> f64 {
    next_think - now + 5.0
}
/// `szombie_paine12`: solid becomes slidebox, but a failed `walkMove(0,0)`
/// retries from paine11 with solid none. Returns (solid, forced next frame).
pub fn szombie_paine12_outcome(walk_move_ok: bool) -> (&'static str, Option<&'static str>) {
    if walk_move_ok {
        (SZOMBIE_RISE_SOLID, None)
    } else {
        (SZOMBIE_SPAWN_SOLID, Some("szombie_paine11"))
    }
}
/// `action(name)` outcomes, in TS `action()` branch order. `Walk` /
/// `Run` carry the `ai(mode, distance)` distance; `Run.clear_in_pain`
/// marks `szombie_run1` (`inPain = 0`); `Walk.idle_sound` marks
/// `szombie_walk19` (one `< 0.2` roll of `SZOMBIE_SOUND_IDLE`), and
/// `Run.dual_idle_sound` marks `szombie_run18` (both independent rolls:
/// `< 0.2` idle, then `> 0.8` idle1). Sound variants name the constant
/// the frame plays. TS's default branch throws
/// `Unknown Shub zombie action ${name}`, represented here as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SzombieFrameAction {
    /// `szombie_stand1`: `ai("stand", 0)`.
    Stand,
    /// `szombie_walk*`: `ai("walk", distance)`; `idle_sound` is true only
    /// for `szombie_walk19`.
    Walk { distance: f64, idle_sound: bool },
    /// `szombie_run*`: `ai("run", distance)`; `clear_in_pain` is true only
    /// for `szombie_run1`; `dual_idle_sound` is true only for
    /// `szombie_run18`.
    Run {
        distance: f64,
        clear_in_pain: bool,
        dual_idle_sound: bool,
    },
    /// `szombie_atta1`: `face()`.
    Face,
    /// `szombie_atta13` / `szombie_attb14` / `szombie_attc12`: `face()`
    /// then `grenade(offset)` (see `SZOMBIE_GRENADE_*`).
    FaceGrenade { offset: [f64; 3] },
    /// `szombie_paina1` / `szombie_paine1` sound part: `SZOMBIE_SOUND_PAIN`.
    /// `szombie_paine1` additionally resets health to `SZOMBIE_HEALTH`
    /// (see `RiseHealth`).
    PainSound,
    /// `szombie_painb1`: `SZOMBIE_SOUND_PAIN1`.
    PainSound1,
    /// `szombie_paina2` / `szombie_paina3` / `szombie_paine25`:
    /// `ai("painforward", distance)`.
    Painforward(f64),
    /// `szombie_paina4` / `szombie_paina5` / `szombie_painb2` /
    /// `szombie_painb3` / `szombie_painb4` / `szombie_paine3`:
    /// `ai("pain", distance)`.
    PainMove(f64),
    /// `szombie_painb9`: `SZOMBIE_SOUND_FALL`, channel `body`.
    FallSound,
    /// `szombie_paine1`: `SZOMBIE_SOUND_PAIN` plus health reset to
    /// `SZOMBIE_HEALTH`.
    RiseHealth,
    /// `szombie_paine10`: `SZOMBIE_SOUND_FALL` (channel `body`), solid
    /// `SZOMBIE_SPAWN_SOLID`, relink (`SZOMBIE_PAIN_E12_WALKMOVE` is not
    /// involved here).
    RiseDown,
    /// `szombie_paine11`: `delay(nextThink - time + 5)` (see
    /// `szombie_paine11_delay`) plus health reset to `SZOMBIE_HEALTH`.
    RiseWait,
    /// `szombie_paine12`: health reset, `SZOMBIE_SOUND_IDLE` (channel
    /// `voice`), solid `SZOMBIE_RISE_SOLID`, `walkMove(0, 0)` check and
    /// relink (see `szombie_paine12_outcome` / `SZOMBIE_PAIN_E12_WALKMOVE`).
    RiseStand,
    /// Unlisted action name: TS throws `Unknown Shub zombie action ${name}`.
    Unknown,
}
/// `action(name)`: full TS `action()` dispatch (prefix `szombie:` optional,
/// matching `szombie_grenade_offset`).
pub fn szombie_frame_action(name: &str) -> SzombieFrameAction {
    match name.strip_prefix("szombie:").unwrap_or(name) {
        "szombie_stand1" => SzombieFrameAction::Stand,
        "szombie_walk1" => SzombieFrameAction::Walk {
            distance: 0.0,
            idle_sound: false,
        },
        "szombie_walk2" => SzombieFrameAction::Walk {
            distance: 2.0,
            idle_sound: false,
        },
        "szombie_walk3" => SzombieFrameAction::Walk {
            distance: 3.0,
            idle_sound: false,
        },
        "szombie_walk5" => SzombieFrameAction::Walk {
            distance: 1.0,
            idle_sound: false,
        },
        "szombie_walk19" => SzombieFrameAction::Walk {
            distance: 0.0,
            idle_sound: true,
        },
        "szombie_run1" => SzombieFrameAction::Run {
            distance: 1.0,
            clear_in_pain: true,
            dual_idle_sound: false,
        },
        "szombie_run2" => SzombieFrameAction::Run {
            distance: 1.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run3" => SzombieFrameAction::Run {
            distance: 0.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run5" => SzombieFrameAction::Run {
            distance: 2.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run6" => SzombieFrameAction::Run {
            distance: 3.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run7" => SzombieFrameAction::Run {
            distance: 4.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run15" => SzombieFrameAction::Run {
            distance: 6.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run16" => SzombieFrameAction::Run {
            distance: 7.0,
            clear_in_pain: false,
            dual_idle_sound: false,
        },
        "szombie_run18" => SzombieFrameAction::Run {
            distance: 8.0,
            clear_in_pain: false,
            dual_idle_sound: true,
        },
        "szombie_atta1" => SzombieFrameAction::Face,
        "szombie_atta13" => SzombieFrameAction::FaceGrenade {
            offset: [-10.0, -22.0, 30.0],
        },
        "szombie_attb14" => SzombieFrameAction::FaceGrenade {
            offset: [-10.0, -24.0, 29.0],
        },
        "szombie_attc12" => SzombieFrameAction::FaceGrenade {
            offset: [-12.0, -19.0, 29.0],
        },
        "szombie_paina1" => SzombieFrameAction::PainSound,
        "szombie_painb1" => SzombieFrameAction::PainSound1,
        "szombie_paina2" => SzombieFrameAction::Painforward(3.0),
        "szombie_paina3" => SzombieFrameAction::Painforward(1.0),
        "szombie_paina4" => SzombieFrameAction::PainMove(1.0),
        "szombie_paina5" => SzombieFrameAction::PainMove(3.0),
        "szombie_painb2" => SzombieFrameAction::PainMove(2.0),
        "szombie_painb3" => SzombieFrameAction::PainMove(8.0),
        "szombie_painb4" => SzombieFrameAction::PainMove(6.0),
        "szombie_painb9" => SzombieFrameAction::FallSound,
        "szombie_paine1" => SzombieFrameAction::RiseHealth,
        "szombie_paine3" => SzombieFrameAction::PainMove(5.0),
        "szombie_paine10" => SzombieFrameAction::RiseDown,
        "szombie_paine11" => SzombieFrameAction::RiseWait,
        "szombie_paine12" => SzombieFrameAction::RiseStand,
        "szombie_paine25" => SzombieFrameAction::Painforward(5.0),
        _ => SzombieFrameAction::Unknown,
    }
}
/// `grenade_touch` outcomes, in TS branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SzombieGrenadeTouch {
    /// Touched its owner: ignored, grenade continues.
    IgnoreOwner,
    /// `monster_oldone_new` / `oldnew_child`: removed, no damage/sound.
    RemoveSilent,
    /// Damageable other: `SZOMBIE_DAMAGE`, `zombie/z_hit.wav`, removed.
    DamageAndRemove,
    /// Anything else: `zombie/z_miss.wav`, velocity/angular zeroed,
    /// touch becomes `SUB_Remove` (grenade itself is not removed yet).
    MissAndStop,
}
/// `grenade_touch` decision. `can_take_damage` is the TS combat read
/// `canTakeDamage === true` for the other actor.
pub fn szombie_grenade_touch(
    is_owner: bool,
    other_classname: &str,
    can_take_damage: bool,
) -> SzombieGrenadeTouch {
    if is_owner {
        SzombieGrenadeTouch::IgnoreOwner
    } else if other_classname == "monster_oldone_new" || other_classname == "oldnew_child" {
        SzombieGrenadeTouch::RemoveSilent
    } else if can_take_damage {
        SzombieGrenadeTouch::DamageAndRemove
    } else {
        SzombieGrenadeTouch::MissAndStop
    }
}

// ---- Orb live remainder (`bosses/orb.ts`) ----

/// Orb bounds (`spec.bounds`, also the MG3 large startup bounds).
pub const ORB_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
/// Orb bounds (`spec.bounds`, also the MG3 large startup bounds).
pub const ORB_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 64.0];
/// Orb model passed to `initMg3Monster` (type 2, size 2).
pub const ORB_MODEL: &str = "progs/teleporter_eye_blink.mdl";
/// Orb `combat_style` source word set at spawn.
pub const ORB_COMBAT_STYLE: f64 = 1.0;
/// Orb pain gate, time half: `painFinished > time` skips pain. Combine
/// with the roll half via `||` so the roll is not consumed when this holds
/// (TS `||` short-circuits the `random()` call the same way).
pub fn orb_pain_finished_blocks(pain_finished: f64, now: f64) -> bool {
    pain_finished > now
}
/// Orb pain gate, roll half: `random * 200 > damage` skips pain.
pub fn orb_pain_roll_blocks(rand: f64, damage: f64) -> bool {
    rand * ORB_PAIN_SCALE > damage
}
/// Orb `painFinished` after an accepted pain: `time + 8`.
pub fn orb_pain_finished(now: f64) -> f64 {
    now + 8.0
}
/// Orb idle sound due when `waitmin < time` (then `orb_waitmin` + sight).
pub fn orb_idle_due(waitmin: f64, now: f64) -> bool {
    waitmin < now
}
/// `orb_fast4` loops to `orb_fast2` while decremented `ammo_nails !== 0`.
pub fn orb_fast4_loops(ammo_nails_after_decrement: f64) -> bool {
    ammo_nails_after_decrement != 0.0
}
/// `orb_pain1` seeds `ammo_shells` for the pain-lightning loop.
pub const ORB_PAIN_SHELLS: f64 = 3.0;
/// `orb_pain2` loops to itself while decremented `ammo_shells !== 0`.
pub fn orb_pain2_loops(ammo_shells_after_decrement: f64) -> bool {
    ammo_shells_after_decrement != 0.0
}
/// `orb_fast5` sliding: `enemy_range < 2 && enemy_visible !== 0`.
pub fn orb_fast5_sliding(enemy_range: f64, enemy_visible: f64) -> bool {
    enemy_range < 2.0 && enemy_visible != 0.0
}
/// `orb_fast5` next frame from the sliding outcome.
pub fn orb_fast5_next_frame(sliding: bool) -> &'static str {
    if sliding {
        "orb_side1"
    } else {
        "orb_run1"
    }
}
/// Reset condition shared by the `tryAttack` bail-out branches:
/// `sliding || attackState !== "straight"`.
pub fn orb_try_attack_needs_reset(sliding: bool, attack_state: &str) -> bool {
    sliding || attack_state != "straight"
}
/// Frame played by the range-3 reset. TS plays `wiz_run1` here (sic);
/// the trace-miss and range-2 resets play `orb_run1`.
pub const ORB_FAR_RESET_FRAME: &str = "wiz_run1";
/// `tryAttack` outcomes, in TS branch order. The `*Reset` outcomes only
/// change state when `orb_try_attack_needs_reset` holds (clear sliding,
/// attackState straight, play the reset frame); all return false in TS
/// except `Missile`, which sets attackState missile and returns true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbTryAttack {
    /// `time < attackFinished` or `enemy_visible === 0`: no side effects.
    NotReady,
    /// Range 3: reset + `ORB_FAR_RESET_FRAME`.
    FarReset,
    /// Enemy/eye origin missing: no side effects.
    NoTarget,
    /// Trace did not hit the enemy: reset + `orb_run1`.
    TraceMiss,
    /// Roll under `orb_ranged_chance`: enter the missile attack.
    Missile,
    /// Failed roll at range 2: reset + `orb_run1`.
    Range2Reset,
    /// Failed roll in close range while not sliding: attackState straight,
    /// sliding set, play `orb_side1`.
    StartSlide,
    /// Failed roll in close range while already sliding: no change.
    ContinueSlide,
}
/// `tryAttack` decision. `attack_ready` is `time >= attackFinished`;
/// `rand` is only consulted after the trace hits the enemy.
pub fn orb_try_attack(
    attack_ready: bool,
    enemy_visible: bool,
    range: i32,
    has_eye_target: bool,
    trace_hits_enemy: bool,
    rand: f64,
    sliding: bool,
) -> OrbTryAttack {
    if !attack_ready || !enemy_visible {
        OrbTryAttack::NotReady
    } else if range == 3 {
        OrbTryAttack::FarReset
    } else if !has_eye_target {
        OrbTryAttack::NoTarget
    } else if !trace_hits_enemy {
        OrbTryAttack::TraceMiss
    } else if rand < orb_ranged_chance(range as usize) {
        OrbTryAttack::Missile
    } else if range == 2 {
        OrbTryAttack::Range2Reset
    } else if !sliding {
        OrbTryAttack::StartSlide
    } else {
        OrbTryAttack::ContinueSlide
    }
}
/// TS blast-local `random()`: `host.random() * 2 - 1`.
pub fn orb_signed_rand(rand: f64) -> f64 {
    rand * 2.0 - 1.0
}
/// Blast spike classname after `launchSpike`.
pub const ORB_SPIKE_CLASSNAME: &str = "rock";
/// Blast spike model.
pub const ORB_SPIKE_MODEL: &str = "progs/rogue/sphere.mdl";
/// Initial `launchSpike` speed (aim*1000), immediately overridden below.
pub const ORB_BLAST_LAUNCH_SPEED: f64 = 1000.0;
/// Charged-spike effects bit (`effects |= 64`, with `frags` set to 1).
pub const ORB_BLAST_CHARGED_EFFECTS: i64 = 64;
/// Blast muzzle: `origin + forward*15`, forward from the basis of
/// `velocityAngles(target - origin)`.
pub fn orb_blast_muzzle(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    vadd(origin, vscale(forward, 15.0))
}
/// Blast flight time to the (unprojected) target: `length(target-muzzle)/speed`.
pub fn orb_blast_flight_time(target: [f64; 3], muzzle: [f64; 3], speed: f64) -> f64 {
    vlen(vsub(target, muzzle)) / speed
}
/// Lead projection: `target + (targetVelocity with z=0) * (time/4)`.
/// A missing enemy contributes the zero velocity.
pub fn orb_blast_projected(
    target: [f64; 3],
    target_velocity: [f64; 3],
    flight_time: f64,
) -> [f64; 3] {
    vadd(
        target,
        vscale(
            [target_velocity[0], target_velocity[1], 0.0],
            flight_time / 4.0,
        ),
    )
}
/// Blast direction: `normalize(projected - muzzle)`.
pub fn orb_blast_direction(projected: [f64; 3], muzzle: [f64; 3]) -> [f64; 3] {
    vnorm(vsub(projected, muzzle))
}
/// Per-spike aim: normalize(direction + right*(signed*0.1) + up*(signed*0.1)).
/// TS jitters against `game.basis` (the muzzle basis), rolls in right,up order.
pub fn orb_blast_aim(
    direction: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    rand_right: f64,
    rand_up: f64,
) -> [f64; 3] {
    vnorm(vadd(
        vadd(direction, vscale(right, orb_signed_rand(rand_right) * 0.1)),
        vscale(up, orb_signed_rand(rand_up) * 0.1),
    ))
}
/// Spike spawn origin: `muzzle + aim*8`.
pub fn orb_blast_spike_origin(muzzle: [f64; 3], aim: [f64; 3]) -> [f64; 3] {
    vadd(muzzle, vscale(aim, 8.0))
}
/// Spike velocity override: `aim * (speed + signed*100)`.
pub fn orb_blast_spike_velocity(aim: [f64; 3], speed: f64, rand: f64) -> [f64; 3] {
    vscale(aim, speed + orb_signed_rand(rand) * 100.0)
}
/// Spike angular velocity: 300*signed per axis, rolled x,y,z in order.
pub fn orb_blast_angular(rand_x: f64, rand_y: f64, rand_z: f64) -> [f64; 3] {
    [
        300.0 * orb_signed_rand(rand_x),
        300.0 * orb_signed_rand(rand_y),
        300.0 * orb_signed_rand(rand_z),
    ]
}
/// Charged spike when the pre-decrement loop `count % 2 === 0`
/// (`frags=1`, `effects |= ORB_BLAST_CHARGED_EFFECTS`).
pub fn orb_blast_is_charged(count_before_decrement: i32) -> bool {
    count_before_decrement % 2 == 0
}
/// `orb_death1` velocity: x/y `-200 + 400*rand`, z `orb_drift_z`.
pub fn orb_death_velocity(rand_x: f64, rand_y: f64, rand_z: f64) -> [f64; 3] {
    [
        -200.0 + 400.0 * rand_x,
        -200.0 + 400.0 * rand_y,
        orb_drift_z(rand_z),
    ]
}
/// `orb_death1` clears this movement flag (`movementFlags &= ~512`).
pub const ORB_DEATH_MOVEMENT_FLAG: i64 = 512;
/// `deathTouch` radius damage amount.
pub const ORB_DEATH_DAMAGE: usize = 100;
/// `deathTouch` colored-explosion color start.
pub const ORB_DEATH_COLOR_START: usize = 244;
/// `deathTouch` colored-explosion color length.
pub const ORB_DEATH_COLOR_LENGTH: usize = 3;
/// `deathTouch` skipped for trigger solids and for bbox solids whose
/// health is 0. A missing target (pass `""`) is not skipped.
pub fn orb_death_touch_blocked(other_solid: &str, other_health: f64) -> bool {
    other_solid == "trigger" || (other_solid == "bbox" && other_health == 0.0)
}
/// `missile_touch` outcomes, in TS branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbMissileTouch {
    /// Touched its owner: ignored, missile continues.
    IgnoreOwner,
    /// Removed with no effect/damage (orb/lava-man/super-shambler other,
    /// sky contents at the missile origin, or plain non-damageable hit
    /// without `frags`).
    RemoveSilent,
    /// Same classname as the missile or a trigger solid: passes through.
    PassThrough,
    /// Damageable other: blood effect + `ORB_DAMAGE`, removed.
    DamageAndRemove,
    /// Non-damageable other with `frags !== 0`: knight-spike effect, removed.
    KnightSpikeAndRemove,
}
/// `missile_touch` decision. `missile_classname` is the spike's own
/// classname (`rock`); a missing other entity passes `other_solid=""`.
pub fn orb_missile_touch(
    is_owner: bool,
    other_classname: &str,
    missile_classname: &str,
    other_solid: &str,
    contents_is_sky: bool,
    can_take_damage: bool,
    frags: f64,
) -> OrbMissileTouch {
    if is_owner {
        OrbMissileTouch::IgnoreOwner
    } else if other_classname == "monster_orb"
        || other_classname == "monster_lava_man"
        || other_classname == "monster_super_shambler"
    {
        OrbMissileTouch::RemoveSilent
    } else if other_classname == missile_classname || other_solid == "trigger" {
        OrbMissileTouch::PassThrough
    } else if contents_is_sky {
        OrbMissileTouch::RemoveSilent
    } else if can_take_damage {
        OrbMissileTouch::DamageAndRemove
    } else if frags != 0.0 {
        OrbMissileTouch::KnightSpikeAndRemove
    } else {
        OrbMissileTouch::RemoveSilent
    }
}
