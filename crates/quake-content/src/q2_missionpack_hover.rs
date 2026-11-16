// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack hover/daedalus kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/hover.ts`
//! (`createRogueHoverDefinitions`: `hover_attack` / `hover_reattack` /
//! `hover_fire_blaster` / `hover_dying` / `hover_dead` plus the
//! daedalus power-armor variant).
//!
//! HOST REMAINDER (documented, not faked): shots, muzzle projection,
//! `fireBlaster/fireBlaster2`, `monsterFlash`, sounds, `throwGib`,
//! motion/ground reads, corpse handling and the power-armor inventory
//! stay host-bound. Every decision below (attack chances, sliding
//! moves, blaster weapon choice, dying rolls, dead-think timing,
//! pain/die moves, corpse bounds) is real TS logic over explicit
//! inputs.

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Hover species stats (base hover; daedalus overrides below).
pub const HOVER_HEALTH: f64 = 240.0;
pub const HOVER_GIB: f64 = -100.0;
pub const HOVER_MASS: f64 = 150.0;
pub const HOVER_MODEL: &str = "models/monsters/hover/tris.md2";
pub const HOVER_CLASSNAME: &str = "monster_hover";
pub const HOVER_KIND: &str = "hover";
pub const HOVER_INITIAL_MOVE: &str = "hover_move_stand";
/// Hover bounds (min/max).
pub const HOVER_BOUNDS: ([f64; 3], [f64; 3]) = ([-24.0, -24.0, -24.0], [24.0, 24.0, 32.0]);
/// Hover blaster flash (`shot(62)`).
pub const HOVER_BLASTER_FLASH: i32 = 62;
/// Daedalus blaster flash (`145`).
pub const HOVER_DAEDALUS_FLASH: i32 = 145;
/// Blaster effects: second-tick frame (`attak104`) gets 64, else 0.
pub const HOVER_BLASTER_EFFECTS: i32 = 64;
/// Blaster fire parameters (`1, 1000`).
pub const HOVER_BLASTER_DAMAGE: i32 = 1;
pub const HOVER_BLASTER_SPEED: i32 = 1000;
/// Daedalus mass override and blaster gate (`>= 200` fires Blaster2).
pub const DAEDALUS_MASS: f64 = 225.0;
pub const HOVER_BLASTER2_MASS: f64 = 200.0;
/// `path()`: below 225 hover sounds, above daedalus sounds.
pub const HOVER_PATH_MASS: f64 = 225.0;
/// Hover sliding bonus when heavier than 150.
pub const HOVER_SLIDE_BONUS_MASS: f64 = 150.0;

/// Sound path prefix by mass (`monsterMass < 225`).
pub fn hover_path(mass: f64, suffix: &str) -> String {
    if mass < HOVER_PATH_MASS {
        format!("hover/hov{suffix}.wav")
    } else {
        format!("daedalus/daed{suffix}.wav")
    }
}

/// Daedalus species overrides.
pub const DAEDALUS_CLASSNAME: &str = "monster_daedalus";
pub const DAEDALUS_KIND: &str = "daedalus";
pub const DAEDALUS_HEALTH: f64 = 450.0;
pub const DAEDALUS_YAW_SPEED: f64 = 25.0;
/// Daedalus power armor (`monsterPowerArmor(context, "screen", 100)`).
pub const DAEDALUS_ARMOR_KIND: &str = "screen";
pub const DAEDALUS_ARMOR_CELLS: i64 = 100;
/// Daedalus idle loop sound.
pub const DAEDALUS_IDLE_SOUND: &str = "daedalus/daedidle1.wav";
/// Daedalus spawn skin.
pub const DAEDALUS_SKIN: i32 = 2;

/// `hover_attack` chance (`skill 0 ? 0 : 1 - 0.5 / skill`, plus 0.1
/// above mass 150).
pub fn hover_attack_chance(skill: i32, mass: f64) -> f64 {
    let base = if skill == 0 { 0.0 } else { 1.0 - 0.5 / skill as f64 };
    base + if mass > HOVER_SLIDE_BONUS_MASS { 0.1 } else { 0.0 }
}

/// `hover_attack` straight test (`random > chance` -> `attack1` straight).
pub fn hover_attack_straight(skill: i32, mass: f64, random: f64) -> bool {
    random > hover_attack_chance(skill, mass)
}

/// `hover_attack` move by branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverAttackMove {
    Straight,
    Sliding,
}

pub fn hover_attack_move(straight: bool) -> &'static str {
    if straight {
        "hover_move_attack1"
    } else {
        "hover_move_attack2"
    }
}

/// `hover_reattack` move by attack state when the enemy is alive,
/// visible and `random <= 0.6` (unexpected states diag + end attack).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverReattack {
    Attack1,
    Attack2,
    EndAttack,
}

pub fn hover_reattack(alive: bool, visible: bool, random: f64, state: &str) -> HoverReattack {
    if alive && visible && random <= 0.6 {
        match state {
            "straight" => return HoverReattack::Attack1,
            "sliding" => return HoverReattack::Attack2,
            _ => return HoverReattack::EndAttack,
        }
    }
    HoverReattack::EndAttack
}

/// `hover_reattack` move name.
pub fn hover_reattack_move(outcome: HoverReattack) -> &'static str {
    match outcome {
        HoverReattack::Attack1 => "hover_move_attack1",
        HoverReattack::Attack2 => "hover_move_attack2",
        HoverReattack::EndAttack => "hover_move_end_attack",
    }
}

// --- `hover_fire_blaster` ---

/// Blaster weapon by mass (`>= 200` -> Blaster2 with effects 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverWeapon {
    Blaster,
    Blaster2,
}

/// `hover_fire_blaster` weapon + flash + effects selection.
pub fn hover_fire_blaster(mass: f64, frame_is_attak104: bool) -> (HoverWeapon, i32, i32) {
    if mass >= HOVER_BLASTER2_MASS {
        (HoverWeapon::Blaster2, HOVER_DAEDALUS_FLASH, 8)
    } else {
        (
            HoverWeapon::Blaster,
            HOVER_BLASTER_FLASH,
            if frame_is_attak104 { HOVER_BLASTER_EFFECTS } else { 0 },
        )
    }
}

/// `hoverFrame.attak104` frame number for the effects gate.
pub const HOVER_ATAK104_FRAME: i64 = 200;

// --- `hover_dying` / `hover_deadthink` / `hover_dead` ---

/// Corpse bounds (`hover_dead`).
pub const HOVER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
/// Corpse linger (`timestamp = now + 15`).
pub const HOVER_CORPSE_LINGER: f64 = 15.0;
/// Dead-think schedule (0.1).
pub const HOVER_DEAD_SCHEDULE: f64 = 0.1;
/// Dying gib damage (120).
pub const HOVER_DYING_DAMAGE: f64 = 120.0;
/// `hover_dying` outcome (grounded -> deadthink; else rerelease rolls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverDying {
    /// `ground !== null`: run the deadthink now.
    DeadThink,
    /// `rereleaseRandom().integer(2) !== 0`: nothing this tick.
    Skip,
    /// Second roll: plain explosion + gib (organic meat or metal).
    Explode { organic: bool },
}

/// `hover_dying`: grounded short-circuits; `roll1` is the outer
/// `integer(2)` (0 continues), `roll2` the organic `integer(2)`
/// (0 = metal, nonzero = meat).
pub fn hover_dying(grounded: bool, roll1: i64, roll2: i64) -> HoverDying {
    if grounded {
        return HoverDying::DeadThink;
    }
    if roll1 != 0 {
        return HoverDying::Skip;
    }
    HoverDying::Explode { organic: roll2 != 0 }
}

/// `hover_dying` gib model + metallic flag for the organic roll.
pub fn hover_dying_gib(organic: bool) -> (&'static str, bool) {
    if organic {
        ("models/objects/gibs/sm_meat/tris.md2", false)
    } else {
        ("models/objects/gibs/sm_metal/tris.md2", true)
    }
}

/// `hoverDeadThink` gate: airborne with time left reschedules 0.1.
pub fn hover_dead_reschedule(grounded: bool, now: f64, timestamp: f64) -> bool {
    !grounded && now < timestamp
}

// --- `pain` / `die` / `blocked` ---

/// `pain`: skin ORs 1 below half health.
pub fn hover_pain_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    if health < max_health / 2.0 { skin | 1 } else { skin }
}

/// `pain` window (`painTime + 3`).
pub const HOVER_PAIN_WINDOW: f64 = 3.0;
/// `pain` first-sound chance (`damage <= 25 ? 0.5 : 0.45 - 0.1 * skill`).
pub fn hover_pain_first_chance(damage: f64, skill: i32) -> f64 {
    if damage <= 25.0 { 0.5 } else { 0.45 - 0.1 * skill as f64 }
}

/// `pain` move (`first ? (light ? pain3 : pain1) : pain2`).
pub fn hover_pain_move(damage: f64, first: bool) -> &'static str {
    if first {
        if damage <= 25.0 { "hover_move_pain3" } else { "hover_move_pain1" }
    } else {
        "hover_move_pain2"
    }
}

/// `die` death sound (`random < 0.5 ? deth1 : deth2`, via `path`).
pub fn hover_death_suffix(random: f64) -> &'static str {
    if random < 0.5 { "deth1" } else { "deth2" }
}

/// `die` gib check (`standardGib(2, 2, sm_meat)`): gibbed/standard
/// path returns early; the dead check returns undefined.
pub const HOVER_DIE_GIB_COUNT: i32 = 2;
pub const HOVER_DIE_GIB_DAMAGE: i32 = 2;
pub const HOVER_DIE_MOVE: &str = "hover_move_death1";
/// `blocked`: rogue blocked-shot chance.
pub fn hover_blocked_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// `sight` / `search` suffixes.
pub const HOVER_SIGHT_SUFFIX: &str = "sght1";
pub fn hover_search_suffix(random: f64) -> &'static str {
    if random < 0.5 { "srch1" } else { "srch2" }
}
