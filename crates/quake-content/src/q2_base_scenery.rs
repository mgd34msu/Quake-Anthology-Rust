// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base scenery. Port of the pure core plus the executable live layer
//! of `src/content/q2/base/entities/scenery.ts` (`Q2BaseScenery`: g_misc.c
//! clocks, decorative models, teleporters, viper bomb, commander body).
//! Think/use/touch/die bodies run over `BaseSceneryLiveHost`
//! (director/world seam); checkpoint capture/restore round-trips the
//! animation/clock tables. The older stub composition in
//! `q2_base_entities_live::SceneryLive` is superseded by
//! `BaseSceneryLive` here, but rewiring it is host work outside this file.

use std::collections::HashMap;

use crate::q2_monster_checkpoint::SavedActorId;

/// Port of `q2ClockText`: style 0 = seconds, 1 = minutes:seconds, else
/// hours:minutes:seconds.
pub fn q2_clock_text(seconds: i64, style: i32) -> String {
    let sec = format!("{:02}", seconds % 60);
    if style == 0 {
        format!("{:>2}", seconds)
    } else if style == 1 {
        format!("{:>2}:{}", seconds / 60, sec)
    } else {
        let hours = seconds / 3600;
        let minutes = (seconds - hours * 3600) / 60;
        format!("{:>2}:{:02}:{}", hours, minutes, sec)
    }
}

/// Clock display capped at 15 chars.
pub fn clock_display(text: impl Into<String>) -> String {
    let text = text.into();
    text.chars().take(15).collect()
}

/// target_string character to frame: digits 0..9, '-' -> 10, ':' -> 11,
/// anything else -> 12.
pub fn string_frame(character: Option<char>) -> i32 {
    match character {
        Some(c) if c.is_ascii_digit() => c as i32 - '0' as i32,
        Some('-') => 10,
        Some(':') => 11,
        _ => 12,
    }
}

/// Animation step: frame + 1, wrapping back to first at end.
pub fn animation_step(frame: i32, first: i32, end: i32) -> i32 {
    let next = frame + 1;
    if next >= end {
        first
    } else {
        next
    }
}

/// Bomb prethink spin rate: diff clamped to [-1, inf), angles from the
/// movedir scaled by (1 + diff) with z = diff, plus a z roll of +10/frame.
pub fn bomb_prethink(
    movedir: [f64; 3],
    timestamp: f64,
    now: f64,
    angles_z: f64,
) -> ([f64; 3], f64) {
    let diff = (timestamp - now).max(-1.0);
    let vec = [movedir[0] * (1.0 + diff), movedir[1] * (1.0 + diff), diff];
    let angles = quake_core::math::vector_to_angles_rule(
        quake_contracts::math::Vec3 {
            x: vec[0] as f32,
            y: vec[1] as f32,
            z: vec[2] as f32,
        },
        quake_core::math::VectorToAnglesRule::Native,
    );
    (
        [angles.x as f64, angles.y as f64, angles.z as f64],
        angles_z + 10.0,
    )
}

/// Viper bomb touch lift: origin z + bounds min z + 1, blast means 27.
pub fn bomb_touch_lift(origin_z: f64, bounds_min_z: f64) -> f64 {
    origin_z + bounds_min_z + 1.0
}
pub const VIPER_BOMB_MEANS: i32 = 27;

/// Clock reset: flag 1 counts up from 0 waiting `count`, flag 2 counts down
/// from count waiting 0.
pub fn clock_reset(spawnflags: i32, count: i64) -> Option<(i64, i64)> {
    if spawnflags & 1 != 0 {
        Some((0, count))
    } else if spawnflags & 2 != 0 {
        Some((count, 0))
    } else {
        None
    }
}

/// Clock done while counting up/down past the wait.
pub fn clock_done(spawnflags: i32, value: i64, wait: i64) -> bool {
    (spawnflags & 1 != 0 && value > wait) || (spawnflags & 2 != 0 && value < wait)
}

// ---------------------------------------------------------------------------
// Live remainder of `Q2BaseScenery` (`base/entities/scenery.ts`): constants,
// pure decision helpers, spawn plans, and the executable think/use/touch/die
// bodies over `BaseSceneryLiveHost`. Pure kernels above stay unchanged.
// ---------------------------------------------------------------------------

/// Hashable actor key for live tables (`SavedActorId` lacks `Hash`/`Eq`).
type SceneryActorKey = (i32, i32);
fn scenery_key(actor: SavedActorId) -> SceneryActorKey {
    (actor.slot, actor.generation)
}
fn scenery_actor(key: SceneryActorKey) -> SavedActorId {
    SavedActorId {
        slot: key.0,
        generation: key.1,
    }
}

/// `animate` default initial delay (`initialDelay = 0.2`).
pub const ANIMATION_DEFAULT_DELAY: f64 = 0.2;
/// `viewthing` initial animation delay (`0.5`).
pub const VIEWTHING_ANIMATION_DELAY: f64 = 0.5;
/// `func_clock` tick period (`schedule(self, 1, clockTick)`).
pub const CLOCK_TICK_DELAY: f64 = 1.0;
/// `func_clock` count-up default count (`count === 0` becomes `3600`).
pub const CLOCK_DEFAULT_COUNT: i64 = 3600;
/// Clock spawnflag: count up (`spawnflags & 1`).
pub const CLOCK_FLAG_COUNT_UP: i32 = 1;
/// Clock spawnflag: count down (`spawnflags & 2`).
pub const CLOCK_FLAG_COUNT_DOWN: i32 = 2;
/// Clock spawnflag: start only when used (`spawnflags & 4` installs
/// `clockUse` instead of auto-scheduling; after a reset it stops again).
pub const CLOCK_FLAG_TRIGGERED: i32 = 4;
/// Clock spawnflag: reusable (`spawnflags & 8` keeps `use` installed and
/// resets instead of stopping when done).
pub const CLOCK_FLAG_MULTI: i32 = 8;
/// Commander collapse thud frame (`frame === 22`).
pub const COMMANDER_THUD_FRAME: i32 = 22;
/// Commander collapse end (reschedules while `frame < 24`).
pub const COMMANDER_COLLAPSE_END: i32 = 24;
/// Commander release lift (`origin + {z: 2}`).
pub const COMMANDER_RELEASE_LIFT: f64 = 2.0;
/// Commander release delay in frames (`5 * frameSeconds()`).
pub const COMMANDER_RELEASE_FRAMES: f64 = 5.0;
/// Commander body combat mass (`mass: 200`, invulnerable).
pub const COMMANDER_MASS: f64 = 200.0;
/// Commander pain/thud sound channel (`game.sound(self, path, 4)`).
pub const COMMANDER_SOUND_CHANNEL: i32 = 4;
/// `misc_viper_bomb` default damage (`damage ||= 1000`).
pub const VIPER_BOMB_DEFAULT_DAMAGE: i32 = 1000;
/// Viper bomb blast radius extra (`radiusDamage(..., damage + 40, 27)`).
pub const VIPER_BOMB_RADIUS_EXTRA: i32 = 40;
/// Viper bomb launch effects bit (`effects |= 16`).
pub const VIPER_BOMB_EFFECTS_BIT: i32 = 16;
/// `misc_teleporter` effects assignment (`effects = 0x20000`).
pub const TELEPORTER_EFFECTS: i32 = 0x20000;
/// Teleport destination body lift (`target.origin + {z: 10}`).
pub const TELEPORTER_LIFT_Z: f64 = 10.0;
/// Teleport effect name (`q2:player-teleport`).
pub const TELEPORTER_EFFECT: &str = "q2:player-teleport";
/// Viper bomb touch effect name (`q2:explosion2`).
pub const VIPER_BOMB_EFFECT: &str = "q2:explosion2";
/// Teleport kill-box trace mask (`0x2010003`).
pub const TELEPORT_KILL_MASK: i32 = 0x2010003;
/// Teleport kill-box damage (`100000`, mod `21`, flags `32`).
pub const TELEPORT_KILL_DAMAGE: i32 = 100000;
/// Teleport kill-box damage mod.
pub const TELEPORT_KILL_MOD: i32 = 21;
/// Teleport kill-box damage flags.
pub const TELEPORT_KILL_FLAGS: i32 = 32;
/// Gib angular-velocity scale (`random() * 200` per axis).
pub const GIB_ANGULAR_SCALE: f64 = 200.0;
/// Gib self-removal delay (`schedule(entity, 30, removeThink)`).
pub const GIB_LIFETIME: f64 = 30.0;
/// Gib effects bit (`effects |= 2`).
pub const GIB_EFFECTS_BIT: i32 = 2;
/// Gib server-flags bit (`serverFlags |= 4`).
pub const GIB_SERVER_FLAGS_BIT: i32 = 4;
/// `target_character` spawn frame (`frame = 12`, the blank glyph).
pub const TARGET_CHARACTER_FRAME: i32 = 12;
/// Missing animation state error (`animateStep` throw).
pub const MISSING_ANIMATION_ERROR: &str = "Missing saved scenery animation";
/// Missing clock state error (`clockState` throw).
pub const MISSING_CLOCK_ERROR: &str = "Missing saved Q2 clock state";
/// Missing restored scenery error (`restore` reference throw).
pub const MISSING_SCENERY_ERROR: &str = "Missing saved Q2 scenery";

/// Think callback names (`Q2BaseScenery::callbacks.think`; the viper-bomb
/// prethink is registered in this map and installed as `prethink`).
pub const BASE_SCENERY_THINK: &[&str] = &[
    "q2_base_scenery_animate",
    "func_clock_think",
    "misc_viper_bomb_prethink",
    "commander_body_think",
    "commander_body_drop",
    "q2_base_scenery_remove",
];
/// Use callback names (`callbacks.use`).
pub const BASE_SCENERY_USE: &[&str] = &[
    "func_clock_use",
    "misc_viper_bomb_use",
    "commander_body_use",
    "misc_blackhole_use",
    "target_string_use",
];
/// Touch callback names (`callbacks.touch`).
pub const BASE_SCENERY_TOUCH: &[&str] = &["teleporter_touch", "misc_viper_bomb_touch"];
/// Die callback names (`callbacks.die`).
pub const BASE_SCENERY_DIE: &[&str] = &["q2_base_scenery_die"];
/// Classnames served by `Q2BaseScenery::spawn`.
pub const BASE_SCENERY_CLASSNAMES: &[&str] = &[
    "viewthing",
    "misc_blackhole",
    "misc_eastertank",
    "misc_easterchick",
    "misc_easterchick2",
    "monster_commander_body",
    "misc_bigviper",
    "misc_viper_bomb",
    "light_mine1",
    "light_mine2",
    "misc_gib_arm",
    "misc_gib_leg",
    "target_character",
    "target_string",
    "func_clock",
    "misc_teleporter",
    "misc_teleporter_dest",
];
/// Whether a classname is served here (`spawn` switch, `false` default).
pub fn base_scenery_serves(classname: &str) -> bool {
    BASE_SCENERY_CLASSNAMES.contains(&classname)
}

/// Local-time clock text (the `clockTick` else branch): hour space-padded
/// to width 2, minute/second zero-padded.
pub fn local_clock_text(hour: i32, minute: i32, second: i32) -> String {
    format!("{:>2}:{:02}:{:02}", hour, minute, second)
}

/// One `clockTick` text step: returns the displayed text and the counter
/// after the step. Count up/down display the pre-step value, then
/// increment/decrement; with neither flag the local time is shown and the
/// counter is untouched. The 15-char cap is applied by the caller
/// (`clock_display`), as in the source (`message.slice(0, 15)`).
pub fn clock_tick_text(
    spawnflags: i32,
    value: i64,
    style: i32,
    local: (i32, i32, i32),
) -> (String, i64) {
    if spawnflags & CLOCK_FLAG_COUNT_UP != 0 {
        (q2_clock_text(value, style), value + 1)
    } else if spawnflags & CLOCK_FLAG_COUNT_DOWN != 0 {
        (q2_clock_text(value, style), value - 1)
    } else {
        (local_clock_text(local.0, local.1, local.2), value)
    }
}

/// `clock` spawn count fix-up: a count-up clock with `count === 0` gets 3600.
pub fn clock_effective_count(spawnflags: i32, count: i64) -> i64 {
    if spawnflags & CLOCK_FLAG_COUNT_UP != 0 && count == 0 {
        CLOCK_DEFAULT_COUNT
    } else {
        count
    }
}

/// How `clock` spawn proceeds (`Q2BaseScenery::clock`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSpawnDecision {
    /// Diagnostic + remove (no target, or count-down with `count === 0`).
    Remove,
    /// Auto-schedule `clockTick` after 1 second.
    ScheduleTick,
    /// Install `clockUse` and wait (`spawnflags & 4`).
    InstallUse,
}

/// `clock` spawn decision: removal when `target === ""` or when counting
/// down from zero; otherwise triggered clocks wait for a use.
pub fn clock_spawn_decision(spawnflags: i32, count: i64, has_target: bool) -> ClockSpawnDecision {
    if !has_target || (spawnflags & CLOCK_FLAG_COUNT_DOWN != 0 && count == 0) {
        ClockSpawnDecision::Remove
    } else if spawnflags & CLOCK_FLAG_TRIGGERED != 0 {
        ClockSpawnDecision::InstallUse
    } else {
        ClockSpawnDecision::ScheduleTick
    }
}

/// `clock` spawn diagnostic; the wording depends only on the count-down
/// flag, matching the source template.
pub fn clock_spawn_diagnostic(spawnflags: i32) -> String {
    if spawnflags & CLOCK_FLAG_COUNT_DOWN != 0 {
        "func_clock without count or target".to_string()
    } else {
        "func_clock without target".to_string()
    }
}

/// Outcome of `clockUse`. `clear_use` is set before the activator check,
/// so even an already-running clock loses its `use` without `& 8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockUseDecision {
    AlreadyRunning { clear_use: bool },
    Start { clear_use: bool },
}

/// `clockUse`: non-multi clocks clear `use`; a clock with an activator
/// already set ignores further uses.
pub fn clock_use_decision(spawnflags: i32, has_activator: bool) -> ClockUseDecision {
    let clear_use = spawnflags & CLOCK_FLAG_MULTI == 0;
    if has_activator {
        ClockUseDecision::AlreadyRunning { clear_use }
    } else {
        ClockUseDecision::Start { clear_use }
    }
}

/// What `clockTick` does once the done test passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockAfterDone {
    /// Not done (or reset already applied): schedule the next tick.
    Reschedule,
    /// Stop without resetting (not multi, or the clock died firing targets).
    Stop,
    /// Reset, then stop (multi + triggered: wait for the next use).
    ResetAndStop,
    /// Reset and keep ticking (multi, not triggered).
    ResetAndReschedule,
}

/// `clockTick` post-done flow (the pathtarget firing happens before this
/// in the live body): without `& 8`, or if the clock is no longer live,
/// it stops; otherwise it resets and only triggered clocks stop.
pub fn clock_after_done(spawnflags: i32, done: bool, is_live: bool) -> ClockAfterDone {
    if !done {
        ClockAfterDone::Reschedule
    } else if spawnflags & CLOCK_FLAG_MULTI == 0 || !is_live {
        ClockAfterDone::Stop
    } else if spawnflags & CLOCK_FLAG_TRIGGERED != 0 {
        ClockAfterDone::ResetAndStop
    } else {
        ClockAfterDone::ResetAndReschedule
    }
}

/// One `commanderCollapse` step: next frame, thud at 22, reschedule < 24.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommanderCollapseStep {
    pub frame: i32,
    pub thud: bool,
    pub reschedule: bool,
}

/// `commanderCollapse`: `frame++`, thud sound at frame 22, think again
/// while the new frame is below 24.
pub fn commander_collapse_step(frame: i32) -> CommanderCollapseStep {
    let frame = frame + 1;
    CommanderCollapseStep {
        frame,
        thud: frame == COMMANDER_THUD_FRAME,
        reschedule: frame < COMMANDER_COLLAPSE_END,
    }
}

/// `commanderRelease` origin: body origin lifted 2 units before the toss.
pub fn commander_release_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + COMMANDER_RELEASE_LIFT]
}

/// Viper bomb spawn damage: `entity.damage ||= 1000` (zero becomes 1000).
pub fn viper_bomb_damage(damage: i32) -> i32 {
    if damage == 0 {
        VIPER_BOMB_DEFAULT_DAMAGE
    } else {
        damage
    }
}

/// Viper bomb blast radius (`current.damage + 40`).
pub fn viper_bomb_radius(damage: i32) -> i32 {
    damage + VIPER_BOMB_RADIUS_EXTRA
}

/// Viper bomb launch velocity: train direction scaled by the viper speed.
pub fn viper_bomb_velocity(direction: [f64; 3], speed: f64) -> [f64; 3] {
    [
        direction[0] * speed,
        direction[1] * speed,
        direction[2] * speed,
    ]
}

/// Gib angular velocity: `random() * 200` on each axis (x, y, z draw order).
pub fn gib_angular_velocity(randoms: [f64; 3]) -> [f64; 3] {
    [
        randoms[0] * GIB_ANGULAR_SCALE,
        randoms[1] * GIB_ANGULAR_SCALE,
        randoms[2] * GIB_ANGULAR_SCALE,
    ]
}

/// Teleport body destination: destination origin lifted 10 units. Note
/// `hooks.teleportPlayer` receives the unlifted origin (see live body).
pub fn teleporter_destination_origin(target_origin: [f64; 3]) -> [f64; 3] {
    [
        target_origin[0],
        target_origin[1],
        target_origin[2] + TELEPORTER_LIFT_Z,
    ]
}

/// Teleporter ambient-loop attenuation: rerelease `3`, otherwise `1`.
pub fn teleporter_attenuation(edition_rerelease: bool) -> f64 {
    if edition_rerelease {
        3.0
    } else {
        1.0
    }
}

/// `stringUse` member filter: `count === 0` members are skipped; with no
/// `team` spawn value only the string entity itself is updated; with a
/// team only members whose team value equals it are updated.
pub fn string_member_selected(
    is_self: bool,
    member_count: i64,
    team: Option<&str>,
    member_team: Option<&str>,
) -> bool {
    if member_count == 0 {
        return false;
    }
    match team {
        None => is_self,
        Some(team) => member_team == Some(team),
    }
}

/// `stringUse` frame for one member: the message character at
/// `count - 1` (missing character maps to the blank frame 12).
pub fn string_frame_for(message: &str, count: i64) -> i32 {
    if count < 1 {
        return string_frame(None);
    }
    string_frame(message.chars().nth((count - 1) as usize))
}

/// Which `Q2BaseScenery::spawn` arm serves a classname.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenerySpawnKind {
    Viewthing,
    Blackhole,
    EasterTank,
    EasterChick,
    EasterChick2,
    CommanderBody,
    BigViper,
    ViperBomb,
    LightMine1,
    LightMine2,
    GibArm,
    GibLeg,
    TargetCharacter,
    TargetString,
    FuncClock,
    Teleporter,
    TeleporterDest,
}

/// Combat creation plan (`host.combat.create` with no armor, no team).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneryCombatPlan {
    pub health: f64,
    pub mass: f64,
    pub invulnerable: bool,
}

/// Pure spawn plan for one classname: the `model()` helper arguments
/// (model path, bounds, solid) plus the field writes around them.
/// `animation` is `(first, end, initial_delay)`; `link_only` marks the
/// light mines, which set a model and link/show without `model()`.
/// Schedules and sub-spawns unique to an arm (commander release, gib
/// removal, teleporter trigger, clock start) live in `BaseSceneryLive::spawn`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScenerySpawnPlan {
    pub kind: ScenerySpawnKind,
    pub model: Option<&'static str>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub solid: Option<&'static str>,
    pub render_flags: Option<i32>,
    pub render_flags_or: i32,
    pub flags_or: i32,
    pub effects: Option<i32>,
    pub effects_or: i32,
    pub server_flags_or: i32,
    pub skin: Option<i32>,
    pub frame: Option<i32>,
    pub motion: Option<&'static str>,
    pub visible: Option<bool>,
    pub use_name: Option<&'static str>,
    pub die_name: Option<&'static str>,
    pub animation: Option<(i32, i32, f64)>,
    pub combat: Option<SceneryCombatPlan>,
    pub link_only: bool,
}

fn base_scenery_plan(kind: ScenerySpawnKind) -> ScenerySpawnPlan {
    ScenerySpawnPlan {
        kind,
        model: None,
        bounds: None,
        solid: None,
        render_flags: None,
        render_flags_or: 0,
        flags_or: 0,
        effects: None,
        effects_or: 0,
        server_flags_or: 0,
        skin: None,
        frame: None,
        motion: None,
        visible: None,
        use_name: None,
        die_name: None,
        animation: None,
        combat: None,
        link_only: false,
    }
}

/// Spawn kind for a classname (`None` = the `default: return false` arm).
pub fn scenery_spawn_kind(classname: &str) -> Option<ScenerySpawnKind> {
    Some(match classname {
        "viewthing" => ScenerySpawnKind::Viewthing,
        "misc_blackhole" => ScenerySpawnKind::Blackhole,
        "misc_eastertank" => ScenerySpawnKind::EasterTank,
        "misc_easterchick" => ScenerySpawnKind::EasterChick,
        "misc_easterchick2" => ScenerySpawnKind::EasterChick2,
        "monster_commander_body" => ScenerySpawnKind::CommanderBody,
        "misc_bigviper" => ScenerySpawnKind::BigViper,
        "misc_viper_bomb" => ScenerySpawnKind::ViperBomb,
        "light_mine1" => ScenerySpawnKind::LightMine1,
        "light_mine2" => ScenerySpawnKind::LightMine2,
        "misc_gib_arm" => ScenerySpawnKind::GibArm,
        "misc_gib_leg" => ScenerySpawnKind::GibLeg,
        "target_character" => ScenerySpawnKind::TargetCharacter,
        "target_string" => ScenerySpawnKind::TargetString,
        "func_clock" => ScenerySpawnKind::FuncClock,
        "misc_teleporter" => ScenerySpawnKind::Teleporter,
        "misc_teleporter_dest" => ScenerySpawnKind::TeleporterDest,
        _ => return None,
    })
}

/// Full pure spawn plan for a classname (every `spawn` arm's data).
pub fn scenery_spawn_plan(classname: &str) -> Option<ScenerySpawnPlan> {
    let kind = scenery_spawn_kind(classname)?;
    let mut plan = base_scenery_plan(kind);
    match kind {
        ScenerySpawnKind::Viewthing => {
            plan.render_flags = Some(64);
            plan.model = Some("models/objects/banner/tris.md2");
            plan.bounds = Some(([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]));
            plan.solid = Some("box");
            plan.animation = Some((0, 7, VIEWTHING_ANIMATION_DELAY));
        }
        ScenerySpawnKind::Blackhole => {
            plan.render_flags = Some(32);
            plan.use_name = Some("misc_blackhole_use");
            plan.model = Some("models/objects/black/tris.md2");
            plan.bounds = Some(([-64.0, -64.0, 0.0], [64.0, 64.0, 8.0]));
            plan.solid = Some("none");
            plan.animation = Some((0, 19, ANIMATION_DEFAULT_DELAY));
        }
        ScenerySpawnKind::EasterTank => {
            plan.model = Some("models/monsters/tank/tris.md2");
            plan.bounds = Some(([-32.0, -32.0, -16.0], [32.0, 32.0, 32.0]));
            plan.solid = Some("box");
            plan.animation = Some((254, 293, ANIMATION_DEFAULT_DELAY));
        }
        ScenerySpawnKind::EasterChick | ScenerySpawnKind::EasterChick2 => {
            plan.model = Some("models/monsters/bitch/tris.md2");
            plan.bounds = Some(([-32.0, -32.0, 0.0], [32.0, 32.0, 32.0]));
            plan.solid = Some("box");
            plan.animation = Some(if kind == ScenerySpawnKind::EasterChick {
                (208, 247, ANIMATION_DEFAULT_DELAY)
            } else {
                (248, 287, ANIMATION_DEFAULT_DELAY)
            });
        }
        ScenerySpawnKind::CommanderBody => {
            plan.render_flags_or = 64;
            plan.flags_or = 16;
            plan.model = Some("models/monsters/commandr/tris.md2");
            plan.bounds = Some(([-32.0, -32.0, 0.0], [32.0, 32.0, 48.0]));
            plan.solid = Some("box");
            plan.combat = Some(SceneryCombatPlan {
                health: 0.0,
                mass: COMMANDER_MASS,
                invulnerable: true,
            });
            plan.use_name = Some("commander_body_use");
        }
        ScenerySpawnKind::BigViper => {
            plan.model = Some("models/ships/bigviper/tris.md2");
            plan.bounds = Some(([-176.0, -120.0, -24.0], [176.0, 120.0, 72.0]));
            plan.solid = Some("box");
        }
        ScenerySpawnKind::ViperBomb => {
            plan.visible = Some(false);
            plan.model = Some("models/objects/bomb/tris.md2");
            plan.bounds = Some(([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]));
            plan.solid = Some("none");
            plan.use_name = Some("misc_viper_bomb_use");
        }
        ScenerySpawnKind::LightMine1 | ScenerySpawnKind::LightMine2 => {
            plan.model = Some(if kind == ScenerySpawnKind::LightMine1 {
                "models/objects/minelite/light1/tris.md2"
            } else {
                "models/objects/minelite/light2/tris.md2"
            });
            plan.link_only = true;
        }
        ScenerySpawnKind::GibArm | ScenerySpawnKind::GibLeg => {
            plan.model = Some(if kind == ScenerySpawnKind::GibArm {
                "models/objects/gibs/arm/tris.md2"
            } else {
                "models/objects/gibs/leg/tris.md2"
            });
            plan.effects_or = GIB_EFFECTS_BIT;
            plan.server_flags_or = GIB_SERVER_FLAGS_BIT;
            plan.combat = Some(SceneryCombatPlan {
                health: 0.0,
                mass: 0.0,
                invulnerable: false,
            });
            plan.die_name = Some("q2_base_scenery_die");
            plan.motion = Some("toss");
            plan.solid = Some("none");
        }
        ScenerySpawnKind::TargetCharacter => {
            plan.frame = Some(TARGET_CHARACTER_FRAME);
            plan.motion = Some("push");
            plan.solid = Some("brush");
        }
        ScenerySpawnKind::TargetString => plan.use_name = Some("target_string_use"),
        ScenerySpawnKind::FuncClock => {}
        ScenerySpawnKind::Teleporter => {
            plan.skin = Some(1);
            plan.effects = Some(TELEPORTER_EFFECTS);
            plan.model = Some("models/objects/dmspot/tris.md2");
            plan.bounds = Some(([-32.0, -32.0, -24.0], [32.0, 32.0, -16.0]));
            plan.solid = Some("box");
        }
        ScenerySpawnKind::TeleporterDest => {
            plan.skin = Some(0);
            plan.model = Some("models/objects/dmspot/tris.md2");
            plan.bounds = Some(([-32.0, -32.0, -24.0], [32.0, 32.0, -16.0]));
            plan.solid = Some("box");
        }
    }
    Some(plan)
}

/// Saved animation entry (`Q2BaseSceneryCheckpoint.animations[number]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseSceneryAnimationEntry {
    pub actor: SavedActorId,
    pub first: i32,
    pub end: i32,
}

/// Saved clock entry (`Q2BaseSceneryCheckpoint.clocks[number]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseSceneryClockEntry {
    pub actor: SavedActorId,
    pub value: i64,
}

/// Scenery checkpoint (`Q2BaseSceneryCheckpoint`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2BaseSceneryCheckpoint {
    pub animations: Vec<BaseSceneryAnimationEntry>,
    pub clocks: Vec<BaseSceneryClockEntry>,
}

/// One teleport kill-box trace result (`host.trace` point trace).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeleportBoxTrace {
    /// Actor hit (`trace.hit.kind === "actor"`), if any.
    pub hit: Option<SavedActorId>,
}

/// Director/world seam for the base-scenery live layer.
///
/// Mirrors `Q2GameServices` (`move`/`solid`/`motion`/`show`/`schedule`/
/// `remove`/`create`/`link`/`targets`/`entity`/`entities`/`useTargets`/
/// `radiusDamage`/`body`), `Q2FoundationHost` (`now`/`frameSeconds`/
/// `random`/`isPlayer`/`actors.isLive`/`bodies`/`trace`/`combat`/`emit`/
/// `callbacks.use`/`options.edition`) and `Q2BaseEntityHooks`
/// (`localTime`/`teleportPlayer`/`movers.getTrainDirection`). All methods
/// default to honest no-ops so in-crate hosts keep compiling; a real host
/// overrides what it executes.
pub trait BaseSceneryLiveHost {
    fn now(&self) -> f64 {
        0.0
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn random(&mut self) -> f64 {
        0.5
    }
    fn is_player(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn is_live(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Live entity exists (`game.entity(actor) !== null`).
    fn has_entity(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Body exists (`host.bodies.read(actor) !== null`).
    fn has_body(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn diagnostic(&mut self, _msg: String) {}
    fn remove(&mut self, _actor: SavedActorId) {}
    fn show(&mut self, _actor: SavedActorId) {}
    fn link(&mut self, _actor: SavedActorId) {}
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    fn frame(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn set_frame(&mut self, _actor: SavedActorId, _frame: i32) {}
    fn body_origin(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body origin when a body exists (`bodies.read(actor)?.origin`).
    fn body_origin_opt(&self, actor: SavedActorId) -> Option<[f64; 3]> {
        if self.has_body(actor) {
            Some(self.body_origin(actor))
        } else {
            None
        }
    }
    fn body_angles(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_bounds(&self, _actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    fn set_origin(&mut self, _actor: SavedActorId, _origin: [f64; 3]) {}
    fn set_angles(&mut self, _actor: SavedActorId, _angles: [f64; 3]) {}
    /// Clear/set ground (`game.move(entity, { ground })` in bomb prethink).
    fn set_ground(&mut self, _actor: SavedActorId, _ground: Option<SavedActorId>) {}
    fn set_velocity(&mut self, _actor: SavedActorId, _velocity: [f64; 3]) {}
    fn set_angular_velocity(&mut self, _actor: SavedActorId, _vel: [f64; 3]) {}
    fn set_model(&mut self, _actor: SavedActorId, _path: &str) {}
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    fn set_solid(&mut self, _actor: SavedActorId, _solid: &str) {}
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    fn sound(&mut self, _actor: SavedActorId, _path: &str) {}
    /// Channeled sound (`game.sound(self, path, channel)`).
    fn sound_channel(&mut self, actor: SavedActorId, path: &str, _channel: i32) {
        self.sound(actor, path);
    }
    /// Looping ambient sound start (teleporter `world/amb10.wav` emit).
    fn ambient_loop(
        &mut self,
        actor: SavedActorId,
        _origin: [f64; 3],
        path: &str,
        _channel: i32,
        _volume: f64,
        _attenuation: f64,
    ) {
        self.sound(actor, path);
    }
    fn emit_effect(&mut self, _effect: &str, _origin: [f64; 3]) {}
    /// Radius damage (`radiusDamage(self, attacker, damage, ignore, radius, mod)`).
    fn radius_damage(
        &mut self,
        _actor: SavedActorId,
        _attacker: SavedActorId,
        _damage: i32,
        _radius: i32,
        _means: i32,
    ) {
    }
    /// Direct damage (`combat.apply` with an `attack` record in the fallback loop).
    fn damage(
        &mut self,
        _target: SavedActorId,
        _inflictor: SavedActorId,
        _attacker: SavedActorId,
        _amount: i32,
        _means: i32,
        _flags: i32,
        _point: [f64; 3],
    ) {
    }
    fn use_targets(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    /// Callback use (`host.callbacks.use(actor, other, activator)`).
    fn use_actor(&mut self, _actor: SavedActorId, _other: SavedActorId, _activator: SavedActorId) {}
    fn targets(&self, _targetname: &str) -> Vec<SavedActorId> {
        Vec::new()
    }
    /// All live entities in host order (`game.entities.values()`).
    fn entities(&self) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn classname(&self, _actor: SavedActorId) -> Option<String> {
        None
    }
    fn spawnflags(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn count(&self, _actor: SavedActorId) -> i64 {
        0
    }
    fn set_count(&mut self, _actor: SavedActorId, _count: i64) {}
    fn wait(&self, _actor: SavedActorId) -> i64 {
        0
    }
    fn set_wait(&mut self, _actor: SavedActorId, _wait: i64) {}
    fn target(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn set_target(&mut self, _actor: SavedActorId, _target: &str) {}
    fn message(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn set_message(&mut self, _actor: SavedActorId, _message: String) {}
    fn enemy(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn set_enemy(&mut self, _actor: SavedActorId, _enemy: Option<SavedActorId>) {}
    fn activator(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn set_activator(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    fn owner(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn set_owner(&mut self, _actor: SavedActorId, _owner: Option<SavedActorId>) {}
    fn damage_field(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    fn speed(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn movedir(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn set_movedir(&mut self, _actor: SavedActorId, _movedir: [f64; 3]) {}
    fn timestamp(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn set_timestamp(&mut self, _actor: SavedActorId, _timestamp: f64) {}
    /// Spawn integer field (`integerField(entity.spawn, key)`, e.g. `style`).
    fn spawn_int(&self, _actor: SavedActorId, _key: &str) -> i32 {
        0
    }
    /// Spawn string value (`entity.spawn.values.get(key)`; `None` = absent,
    /// which `stringUse` distinguishes from an empty `team`).
    fn spawn_value(&self, _actor: SavedActorId, _key: &str) -> Option<String> {
        None
    }
    fn set_use(&mut self, _actor: SavedActorId, _use_name: Option<&str>) {}
    fn set_touch(&mut self, _actor: SavedActorId, _touch: Option<&str>) {}
    fn set_die(&mut self, _actor: SavedActorId, _die: Option<&str>) {}
    fn set_prethink(&mut self, _actor: SavedActorId, _prethink: Option<&str>) {}
    fn set_skin(&mut self, _actor: SavedActorId, _skin: i32) {}
    fn set_effects(&mut self, _actor: SavedActorId, _effects: i32) {}
    fn or_effects(&mut self, _actor: SavedActorId, _bits: i32) {}
    fn set_render_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn or_render_flags(&mut self, _actor: SavedActorId, _bits: i32) {}
    fn or_flags(&mut self, _actor: SavedActorId, _bits: i32) {}
    fn or_server_flags(&mut self, _actor: SavedActorId, _bits: i32) {}
    /// Create an entity (`game.create(classname)`, teleporter trigger).
    fn create_entity(&mut self, _classname: &str) -> Option<SavedActorId> {
        None
    }
    /// Wall-clock local time (`hooks.localTime()`).
    fn local_time(&self) -> (i32, i32, i32) {
        (0, 0, 0)
    }
    /// Player teleport hook (unlifted destination origin and angles).
    fn teleport_player(&mut self, _player: SavedActorId, _origin: [f64; 3], _angles: [f64; 3]) {}
    /// Train direction hook (`hooks.movers.getTrainDirection`).
    fn get_train_direction(&self, _train: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn edition_rerelease(&self) -> bool {
        false
    }
    /// Owned-body resolution (`host.actors.resolveOwned`).
    fn resolve_owned(&self, actor: SavedActorId) -> Option<SavedActorId> {
        Some(actor)
    }
    fn unlink_body(&mut self, _actor: SavedActorId) {}
    fn link_body(&mut self, _actor: SavedActorId) {}
    /// Body write (`host.bodies.write` with zero velocity/angles on teleport).
    fn write_body(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _velocity: [f64; 3],
        _angles: [f64; 3],
    ) {
    }
    /// Point box trace (teleport kill-box fallback loop).
    fn trace_box_at(
        &self,
        _origin: [f64; 3],
        _bounds: ([f64; 3], [f64; 3]),
        _ignore: SavedActorId,
        _mask: i32,
    ) -> TeleportBoxTrace {
        TeleportBoxTrace::default()
    }
    /// Telefrag sweep for a live player entity (`killQ2Box`).
    fn kill_box(&mut self, _player: SavedActorId) {}
    /// Combat creation (commander body and gibs; can-take-damage is true).
    fn create_combat(
        &mut self,
        _actor: SavedActorId,
        _health: f64,
        _mass: f64,
        _invulnerable: bool,
    ) {
    }
}

/// The shared `model()` helper: set model, bounds and solid, then show.
fn apply_scenery_model(
    actor: SavedActorId,
    plan: &ScenerySpawnPlan,
    host: &mut dyn BaseSceneryLiveHost,
) {
    if let Some(path) = plan.model {
        host.set_model(actor, path);
    }
    if let Some((min, max)) = plan.bounds {
        host.set_bounds(actor, min, max);
    }
    if let Some(solid) = plan.solid {
        host.set_solid(actor, solid);
    }
    host.show(actor);
}

/// Live scenery tables and callback bodies (`Q2BaseScenery`).
///
/// `animations`/`clocks` are the `WeakMap`s of the source, keyed by saved
/// actor id. Missing-state throws in TS (`Missing saved ...`) surface here
/// as a host diagnostic plus a stopped callback, except `restore`, which
/// returns the error as `Err` like the other checkpoint restores.
#[derive(Clone, Debug, Default)]
pub struct BaseSceneryLive {
    pub animations: HashMap<SceneryActorKey, (i32, i32)>,
    pub clocks: HashMap<SceneryActorKey, i64>,
}

impl BaseSceneryLive {
    pub fn new() -> Self {
        Self::default()
    }

    /// Animation entry for an actor, if any.
    pub fn animation(&self, actor: SavedActorId) -> Option<(i32, i32)> {
        self.animations.get(&scenery_key(actor)).copied()
    }

    /// Clock counter for an actor, if any.
    pub fn clock_value(&self, actor: SavedActorId) -> Option<i64> {
        self.clocks.get(&scenery_key(actor)).copied()
    }

    /// Register an animation without scheduling (`animations.set` only).
    pub fn insert_animation(&mut self, actor: SavedActorId, first: i32, end: i32) {
        self.animations.insert(scenery_key(actor), (first, end));
    }

    /// Register a clock counter (`clocks.set`).
    pub fn insert_clock(&mut self, actor: SavedActorId, value: i64) {
        self.clocks.insert(scenery_key(actor), value);
    }

    /// `animate`: record the range, jump to `first`, show, first step
    /// after `initial_delay` (0.2 unless the arm passes another).
    pub fn animate(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
        first: i32,
        end: i32,
        initial_delay: f64,
    ) {
        self.insert_animation(actor, first, end);
        host.set_frame(actor, first);
        host.show(actor);
        host.schedule(actor, "q2_base_scenery_animate", initial_delay);
    }

    /// `q2_base_scenery_animate` (`animateStep`): advance/wrap, show,
    /// reschedule every frame.
    pub fn animate_step(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        let Some((first, end)) = self.animation(actor) else {
            host.diagnostic(MISSING_ANIMATION_ERROR.to_string());
            return;
        };
        host.set_frame(actor, animation_step(host.frame(actor), first, end));
        host.show(actor);
        host.schedule(actor, "q2_base_scenery_animate", host.frame_seconds());
    }

    /// `resetClock`: clear the activator, then seed value/wait by flag.
    fn reset_clock(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) -> bool {
        if self.clock_value(actor).is_none() {
            host.diagnostic(MISSING_CLOCK_ERROR.to_string());
            return false;
        }
        host.set_activator(actor, None);
        if let Some((value, wait)) = clock_reset(host.spawnflags(actor), host.count(actor)) {
            self.insert_clock(actor, value);
            host.set_wait(actor, wait);
        }
        true
    }

    /// `func_clock_think` (`clockTick`): resolve the display (cached
    /// `enemy`, else first target), render the text onto it, fire the
    /// pathtarget when done, then reset/stop or reschedule in 1 second.
    pub fn clock_tick(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        let Some(value) = self.clock_value(actor) else {
            host.diagnostic(MISSING_CLOCK_ERROR.to_string());
            return;
        };
        let mut display = host
            .enemy(actor)
            .filter(|candidate| host.has_entity(*candidate));
        if display.is_none() {
            display = host.targets(&host.target(actor)).first().copied();
            host.set_enemy(actor, display);
        }
        let Some(display) = display else { return };
        let flags = host.spawnflags(actor);
        let (text, next_value) = clock_tick_text(
            flags,
            value,
            host.spawn_int(actor, "style"),
            host.local_time(),
        );
        self.insert_clock(actor, next_value);
        let text = clock_display(text);
        host.set_message(actor, text.clone());
        host.set_message(display, text);
        host.use_actor(display, actor, actor);
        if clock_done(flags, next_value, host.wait(actor)) {
            let path_target = host.spawn_value(actor, "pathtarget").unwrap_or_default();
            if !path_target.is_empty() {
                let previous_target = host.target(actor);
                let previous_message = host.message(actor);
                host.set_target(actor, &path_target);
                host.set_message(actor, String::new());
                host.use_targets(actor, host.activator(actor));
                host.set_target(actor, &previous_target);
                host.set_message(actor, previous_message);
            }
            match clock_after_done(flags, true, host.is_live(actor)) {
                ClockAfterDone::Stop => return,
                ClockAfterDone::ResetAndStop => {
                    self.reset_clock(actor, host);
                    return;
                }
                ClockAfterDone::ResetAndReschedule => {
                    self.reset_clock(actor, host);
                }
                ClockAfterDone::Reschedule => {}
            }
        }
        host.schedule(actor, "func_clock_think", CLOCK_TICK_DELAY);
    }

    /// `func_clock_use` (`clockUse`): single-use clocks drop `use` first;
    /// a running clock ignores the use; otherwise run a tick immediately.
    pub fn clock_use(
        &mut self,
        actor: SavedActorId,
        _other: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn BaseSceneryLiveHost,
    ) {
        match clock_use_decision(host.spawnflags(actor), host.activator(actor).is_some()) {
            ClockUseDecision::AlreadyRunning { clear_use } => {
                if clear_use {
                    host.set_use(actor, None);
                }
            }
            ClockUseDecision::Start { clear_use } => {
                if clear_use {
                    host.set_use(actor, None);
                }
                host.set_activator(actor, activator);
                self.clock_tick(actor, host);
            }
        }
    }

    /// `commander_body_use` (`commanderUse`): pain sound, then collapse.
    pub fn commander_use(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        host.sound_channel(actor, "tank/pain.wav", COMMANDER_SOUND_CHANNEL);
        host.schedule(actor, "commander_body_think", host.frame_seconds());
    }

    /// `commander_body_think` (`commanderCollapse`).
    pub fn commander_collapse(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        let step = commander_collapse_step(host.frame(actor));
        host.set_frame(actor, step.frame);
        host.show(actor);
        if step.thud {
            host.sound_channel(actor, "tank/thud.wav", COMMANDER_SOUND_CHANNEL);
        }
        if step.reschedule {
            host.schedule(actor, "commander_body_think", host.frame_seconds());
        }
    }

    /// `commander_body_drop` (`commanderRelease`): lift 2, then toss.
    pub fn commander_release(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        host.set_origin(actor, commander_release_origin(host.body_origin(actor)));
        host.set_motion(actor, "toss");
    }

    /// `misc_blackhole_use` / `q2_base_scenery_remove` / die (`removeUse`/
    /// `removeThink`/`removeDie` all just remove the entity).
    pub fn remove(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        host.remove(actor);
    }

    /// `misc_viper_bomb_prethink` (`bombPrethink`): aim along the launch
    /// direction scaled by the clamped time diff, keep rolling +10/frame,
    /// and clear the ground link. The Z from the angle conversion is
    /// discarded in favor of the accumulated roll, as in the source.
    pub fn viper_bomb_prethink(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        let (angles, roll) = bomb_prethink(
            host.movedir(actor),
            host.timestamp(actor),
            host.now(),
            host.body_angles(actor)[2],
        );
        host.set_ground(actor, None);
        host.set_angles(actor, [angles[0], angles[1], roll]);
    }

    /// `misc_viper_bomb_touch` (`bombTouch`): fire targets first; if the
    /// bomb survived that, lift out of the floor, blast, flash, remove.
    pub fn viper_bomb_touch(
        &mut self,
        actor: SavedActorId,
        _other: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
    ) {
        host.use_targets(actor, host.activator(actor));
        if !host.is_live(actor) {
            return;
        }
        let origin = host.body_origin(actor);
        let lift = bomb_touch_lift(origin[2], host.body_bounds(actor).0[2]);
        host.set_origin(actor, [origin[0], origin[1], lift]);
        let damage = host.damage_field(actor);
        host.radius_damage(
            actor,
            actor,
            damage,
            viper_bomb_radius(damage),
            VIPER_BOMB_MEANS,
        );
        host.emit_effect(VIPER_BOMB_EFFECT, host.body_origin(actor));
        host.remove(actor);
    }

    /// `misc_viper_bomb_use` (`bombUse`): launch along the first
    /// `misc_viper` train direction at its speed as a toss.
    pub fn viper_bomb_use(
        &mut self,
        actor: SavedActorId,
        _other: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn BaseSceneryLiveHost,
    ) {
        let viper = host
            .entities()
            .into_iter()
            .find(|candidate| host.classname(*candidate).as_deref() == Some("misc_viper"));
        let Some(viper) = viper else {
            host.diagnostic("misc_viper_bomb has no misc_viper".to_string());
            return;
        };
        let direction = host.get_train_direction(viper);
        host.set_movedir(actor, direction);
        host.set_timestamp(actor, host.now());
        host.set_visible(actor, true);
        host.set_use(actor, None);
        host.set_activator(actor, activator);
        host.or_effects(actor, VIPER_BOMB_EFFECTS_BIT);
        host.set_velocity(actor, viper_bomb_velocity(direction, host.speed(viper)));
        host.set_solid(actor, "box");
        host.set_motion(actor, "toss");
        host.show(actor);
        host.set_prethink(actor, Some("misc_viper_bomb_prethink"));
        host.set_touch(actor, Some("misc_viper_bomb_touch"));
    }

    /// `target_string_use` (`stringUse`): write each selected member's
    /// frame from the message character at its `count - 1`.
    pub fn string_use(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        let team = host.spawn_value(actor, "team");
        let message = host.message(actor);
        for member in host.entities() {
            let member_team = host.spawn_value(member, "team");
            if !string_member_selected(
                member == actor,
                host.count(member),
                team.as_deref(),
                member_team.as_deref(),
            ) {
                continue;
            }
            host.set_frame(member, string_frame_for(&message, host.count(member)));
            host.show(member);
        }
    }

    /// `teleporter_touch`: players only. The body is written to the lifted
    /// destination with zero velocity/angles while `teleportPlayer` gets
    /// the unlifted origin/angles; teleport effects fire at the (owner)
    /// origin and the lifted destination; then the telefrag sweep runs —
    /// `killQ2Box` for a live player entity, the inline trace loop for a
    /// foreign body — and the body is relinked.
    pub fn teleporter_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
    ) {
        if !host.is_player(other) {
            return;
        }
        let target_name = host.target(actor);
        let destination = host.targets(&target_name).first().copied();
        let player_entity = host.has_entity(other);
        let owned = host.resolve_owned(other);
        let has_body = host.has_body(other);
        let Some(destination) = destination else {
            host.diagnostic(format!("Teleporter destination missing: {target_name}"));
            return;
        };
        let (Some(owned), true) = (owned, has_body) else {
            return;
        };
        let target_origin = host.body_origin(destination);
        let target_angles = host.body_angles(destination);
        let origin = teleporter_destination_origin(target_origin);
        host.unlink_body(owned);
        host.write_body(owned, origin, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        host.teleport_player(other, target_origin, target_angles);
        let source_origin = match host.owner(actor) {
            None => host.body_origin(actor),
            Some(owner) => host
                .body_origin_opt(owner)
                .unwrap_or_else(|| host.body_origin(actor)),
        };
        host.emit_effect(TELEPORTER_EFFECT, source_origin);
        host.emit_effect(TELEPORTER_EFFECT, origin);
        if player_entity {
            host.kill_box(other);
        } else {
            loop {
                let trace =
                    host.trace_box_at(origin, host.body_bounds(other), other, TELEPORT_KILL_MASK);
                let Some(victim) = trace.hit else { break };
                host.damage(
                    victim,
                    other,
                    other,
                    TELEPORT_KILL_DAMAGE,
                    TELEPORT_KILL_MOD,
                    TELEPORT_KILL_FLAGS,
                    origin,
                );
                let check =
                    host.trace_box_at(origin, host.body_bounds(other), other, TELEPORT_KILL_MASK);
                if check.hit == Some(victim) {
                    break;
                }
            }
        }
        host.link_body(owned);
    }

    /// `func_clock` spawn (`clock`): validate, fix the count, seed/reset
    /// state, then wait for a use or start ticking. Returns whether the
    /// clock survived spawn (the `spawn` switch returns `true` either way).
    pub fn clock_spawn(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) -> bool {
        let flags = host.spawnflags(actor);
        match clock_spawn_decision(flags, host.count(actor), !host.target(actor).is_empty()) {
            ClockSpawnDecision::Remove => {
                host.diagnostic(clock_spawn_diagnostic(flags));
                host.remove(actor);
                false
            }
            decision => {
                let count = clock_effective_count(flags, host.count(actor));
                if count != host.count(actor) {
                    host.set_count(actor, count);
                }
                self.insert_clock(actor, 0);
                self.reset_clock(actor, host);
                if decision == ClockSpawnDecision::InstallUse {
                    host.set_use(actor, Some("func_clock_use"));
                } else {
                    host.schedule(actor, "func_clock_think", CLOCK_TICK_DELAY);
                }
                true
            }
        }
    }

    /// `misc_viper_bomb` spawn (`viperBomb`): hidden, default damage,
    /// bomb model, armed with `bombUse`.
    pub fn viper_bomb_spawn(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        host.set_visible(actor, false);
        host.set_damage(actor, viper_bomb_damage(host.damage_field(actor)));
        if let Some(plan) = scenery_spawn_plan("misc_viper_bomb") {
            apply_scenery_model(actor, &plan, host);
        }
        host.set_use(actor, Some("misc_viper_bomb_use"));
    }

    /// `misc_teleporter` spawn (`teleporter`): pad model plus a looping
    /// ambient sound, and a separate invisible `teleporter_trigger`.
    pub fn teleporter_spawn(&mut self, actor: SavedActorId, host: &mut dyn BaseSceneryLiveHost) {
        if host.target(actor).is_empty() {
            host.diagnostic("teleporter without a target".to_string());
            host.remove(actor);
            return;
        }
        host.set_skin(actor, 1);
        host.set_effects(actor, TELEPORTER_EFFECTS);
        if let Some(plan) = scenery_spawn_plan("misc_teleporter") {
            apply_scenery_model(actor, &plan, host);
        }
        host.ambient_loop(
            actor,
            host.body_origin(actor),
            "world/amb10.wav",
            0,
            1.0,
            teleporter_attenuation(host.edition_rerelease()),
        );
        let Some(trigger) = host.create_entity("teleporter_trigger") else {
            return;
        };
        host.set_target(trigger, &host.target(actor));
        host.set_owner(trigger, Some(actor));
        host.set_visible(trigger, false);
        host.set_origin(trigger, host.body_origin(actor));
        host.set_bounds(trigger, [-8.0, -8.0, 8.0], [8.0, 8.0, 24.0]);
        host.set_touch(trigger, Some("teleporter_touch"));
        host.set_solid(trigger, "trigger");
    }

    /// Gib arm/leg spawn: gib model, random spin, damageable combat,
    /// toss with no solid, remove on death or after 30 seconds.
    fn gib_spawn(
        &mut self,
        actor: SavedActorId,
        plan: &ScenerySpawnPlan,
        host: &mut dyn BaseSceneryLiveHost,
    ) {
        if let Some(path) = plan.model {
            host.set_model(actor, path);
        }
        host.or_effects(actor, plan.effects_or);
        host.or_server_flags(actor, plan.server_flags_or);
        let randoms = [host.random(), host.random(), host.random()];
        host.set_angular_velocity(actor, gib_angular_velocity(randoms));
        if let Some(combat) = plan.combat {
            host.create_combat(actor, combat.health, combat.mass, combat.invulnerable);
        }
        host.set_die(actor, plan.die_name);
        host.set_motion(actor, "toss");
        host.set_solid(actor, "none");
        host.show(actor);
        host.schedule(actor, "q2_base_scenery_remove", GIB_LIFETIME);
    }

    /// Spawn dispatch (`Q2BaseScenery::spawn` switch; `false` = unserved).
    /// Model/bounds/solid/animation come from `scenery_spawn_plan`; arms
    /// with their own helper in TS (`clock`, `teleporter`, `viperBomb`)
    /// delegate to the matching method above.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn BaseSceneryLiveHost,
    ) -> bool {
        let Some(plan) = scenery_spawn_plan(classname) else {
            return false;
        };
        match plan.kind {
            ScenerySpawnKind::Viewthing => {
                if let Some(flags) = plan.render_flags {
                    host.set_render_flags(actor, flags);
                }
                apply_scenery_model(actor, &plan, host);
                if let Some((first, end, delay)) = plan.animation {
                    self.animate(actor, host, first, end, delay);
                }
            }
            ScenerySpawnKind::Blackhole => {
                if let Some(flags) = plan.render_flags {
                    host.set_render_flags(actor, flags);
                }
                host.set_use(actor, plan.use_name);
                apply_scenery_model(actor, &plan, host);
                if let Some((first, end, delay)) = plan.animation {
                    self.animate(actor, host, first, end, delay);
                }
            }
            ScenerySpawnKind::EasterTank
            | ScenerySpawnKind::EasterChick
            | ScenerySpawnKind::EasterChick2 => {
                apply_scenery_model(actor, &plan, host);
                if let Some((first, end, delay)) = plan.animation {
                    self.animate(actor, host, first, end, delay);
                }
            }
            ScenerySpawnKind::CommanderBody => {
                host.or_render_flags(actor, plan.render_flags_or);
                host.or_flags(actor, plan.flags_or);
                apply_scenery_model(actor, &plan, host);
                if let Some(combat) = plan.combat {
                    host.create_combat(actor, combat.health, combat.mass, combat.invulnerable);
                }
                host.set_use(actor, plan.use_name);
                host.schedule(
                    actor,
                    "commander_body_drop",
                    COMMANDER_RELEASE_FRAMES * host.frame_seconds(),
                );
            }
            ScenerySpawnKind::BigViper => apply_scenery_model(actor, &plan, host),
            ScenerySpawnKind::ViperBomb => self.viper_bomb_spawn(actor, host),
            ScenerySpawnKind::LightMine1 | ScenerySpawnKind::LightMine2 => {
                if let Some(path) = plan.model {
                    host.set_model(actor, path);
                }
                host.link(actor);
                host.show(actor);
            }
            ScenerySpawnKind::GibArm | ScenerySpawnKind::GibLeg => {
                self.gib_spawn(actor, &plan, host)
            }
            ScenerySpawnKind::TargetCharacter => {
                if let Some(frame) = plan.frame {
                    host.set_frame(actor, frame);
                }
                if let Some(motion) = plan.motion {
                    host.set_motion(actor, motion);
                }
                if let Some(solid) = plan.solid {
                    host.set_solid(actor, solid);
                }
                host.show(actor);
            }
            ScenerySpawnKind::TargetString => host.set_use(actor, plan.use_name),
            ScenerySpawnKind::FuncClock => {
                self.clock_spawn(actor, host);
            }
            ScenerySpawnKind::Teleporter => self.teleporter_spawn(actor, host),
            ScenerySpawnKind::TeleporterDest => {
                if let Some(skin) = plan.skin {
                    host.set_skin(actor, skin);
                }
                apply_scenery_model(actor, &plan, host);
            }
        }
        true
    }

    /// Think dispatch by registered name (`callbacks.think`); `false` for
    /// an unknown name. The bomb prethink is dispatched here too, as it is
    /// registered in the think map even though installed as `prethink`.
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
    ) -> bool {
        match name {
            "q2_base_scenery_animate" => self.animate_step(actor, host),
            "func_clock_think" => self.clock_tick(actor, host),
            "misc_viper_bomb_prethink" => self.viper_bomb_prethink(actor, host),
            "commander_body_think" => self.commander_collapse(actor, host),
            "commander_body_drop" => self.commander_release(actor, host),
            "q2_base_scenery_remove" => self.remove(actor, host),
            _ => return false,
        }
        true
    }

    /// Use dispatch by registered name (`callbacks.use`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn BaseSceneryLiveHost,
    ) -> bool {
        match name {
            "func_clock_use" => self.clock_use(actor, other, activator, host),
            "misc_viper_bomb_use" => self.viper_bomb_use(actor, other, activator, host),
            "commander_body_use" => self.commander_use(actor, host),
            "misc_blackhole_use" => self.remove(actor, host),
            "target_string_use" => self.string_use(actor, host),
            _ => return false,
        }
        true
    }

    /// Touch dispatch by registered name (`callbacks.touch`).
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
    ) -> bool {
        match name {
            "teleporter_touch" => self.teleporter_touch(actor, other, host),
            "misc_viper_bomb_touch" => self.viper_bomb_touch(actor, other, host),
            _ => return false,
        }
        true
    }

    /// Die dispatch by registered name (`callbacks.die`).
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn BaseSceneryLiveHost,
    ) -> bool {
        match name {
            "q2_base_scenery_die" => self.remove(actor, host),
            _ => return false,
        }
        true
    }

    /// Capture (`capture(game)`): walk live entities in host order and
    /// emit animation/clock entries for the ones with saved state.
    pub fn capture(&self, entities: &[SavedActorId]) -> Q2BaseSceneryCheckpoint {
        let mut checkpoint = Q2BaseSceneryCheckpoint::default();
        for actor in entities {
            if let Some((first, end)) = self.animation(*actor) {
                checkpoint.animations.push(BaseSceneryAnimationEntry {
                    actor: *actor,
                    first,
                    end,
                });
            }
            if let Some(value) = self.clock_value(*actor) {
                checkpoint.clocks.push(BaseSceneryClockEntry {
                    actor: *actor,
                    value,
                });
            }
        }
        checkpoint
    }

    /// Restore (`restore(game, checkpoint)`): every saved actor must
    /// resolve (`restoreQ2Actor` + entity lookup, else
    /// `Missing saved Q2 scenery`); validation runs before any table is
    /// cleared, unlike the TS clear-then-fill, so a failed restore
    /// leaves live state intact.
    pub fn restore(
        &mut self,
        checkpoint: &Q2BaseSceneryCheckpoint,
        resolve_actor: &impl Fn(&SavedActorId) -> bool,
    ) -> Result<(), String> {
        for entry in &checkpoint.animations {
            if !resolve_actor(&entry.actor) {
                return Err(MISSING_SCENERY_ERROR.to_string());
            }
        }
        for entry in &checkpoint.clocks {
            if !resolve_actor(&entry.actor) {
                return Err(MISSING_SCENERY_ERROR.to_string());
            }
        }
        self.animations.clear();
        self.clocks.clear();
        for entry in &checkpoint.animations {
            self.insert_animation(entry.actor, entry.first, entry.end);
        }
        for entry in &checkpoint.clocks {
            self.insert_clock(entry.actor, entry.value);
        }
        Ok(())
    }

    /// Actor reconstruction for hosts iterating live tables.
    pub fn saved_actor(key: (i32, i32)) -> SavedActorId {
        scenery_actor(key)
    }
}

/// `BecomeExplosion1` CTF crusher rescue outcome (`ctf/g_misc.c:309-330`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BecomeExplosion1Rescue {
    /// Crushed `item_flag_team1` or `item_flag_team2`: reset flag and broadcast return.
    ResetFlag { team: i32, message: String },
    /// Crushed `item_tech1`..`item_tech4`: respawn the tech instead of destroying it.
    RespawnTech,
    /// Regular entity: proceed with normal explosion and free.
    Explode,
}

/// Intercepts crushed CTF flags and techs before freeing (`ctf/g_misc.c:309-330`).
pub fn become_explosion1_rescue(classname: &str) -> BecomeExplosion1Rescue {
    match classname {
        "item_flag_team1" => BecomeExplosion1Rescue::ResetFlag {
            team: 1,
            message: "The RED flag has returned!\n".to_string(),
        },
        "item_flag_team2" => BecomeExplosion1Rescue::ResetFlag {
            team: 2,
            message: "The BLUE flag has returned!\n".to_string(),
        },
        "item_tech1" | "item_tech2" | "item_tech3" | "item_tech4" => {
            BecomeExplosion1Rescue::RespawnTech
        }
        _ => BecomeExplosion1Rescue::Explode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn become_explosion1_rescues_flags_and_techs() {
        assert_eq!(
            become_explosion1_rescue("item_flag_team1"),
            BecomeExplosion1Rescue::ResetFlag {
                team: 1,
                message: "The RED flag has returned!\n".to_string(),
            }
        );
        assert_eq!(
            become_explosion1_rescue("item_flag_team2"),
            BecomeExplosion1Rescue::ResetFlag {
                team: 2,
                message: "The BLUE flag has returned!\n".to_string(),
            }
        );
        assert_eq!(
            become_explosion1_rescue("item_tech4"),
            BecomeExplosion1Rescue::RespawnTech
        );
        assert_eq!(
            become_explosion1_rescue("func_explosive"),
            BecomeExplosion1Rescue::Explode
        );
    }
}
