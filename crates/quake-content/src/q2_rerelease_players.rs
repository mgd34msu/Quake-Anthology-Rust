// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease player kernels. Pure core of
//! `src/content/q2/rerelease/players.ts`: userinfo parsing, coop lives,
//! cloak alpha, and respawn timing.

use std::collections::HashMap;

use crate::q2_player::{
    info_number, q2_userinfo, userinfo_get, IntermissionKind, Q2PlayersLiveHost, PLAYER_CALLBACKS,
};
use crate::q2_rerelease_environment::{
    q2_rerelease_falling_damage, q2_rerelease_world_effects, RereleaseEffectsInputs,
    RereleaseEffectsState, RereleaseEnvEvent, RereleaseFallingInputs, RereleaseFallingOutcome,
};
use crate::q2_rerelease_spawns::{
    rerelease_spawn_dispatch, RereleaseSpawnDispatch, START_DROP_THINK,
};

/// Userinfo slice cap.
pub const USERINFO_CAP: usize = 2047;
/// Name slice cap.
pub const NAME_CAP: usize = 31;
/// FOV clamp.
pub const FOV_MIN: i32 = 1;
pub const FOV_MAX: i32 = 160;
/// Hand clamp.
pub const HAND_MAX: i32 = 2;
/// Autoswitch clamp.
pub const AUTOSWITCH_MAX: i32 = 3;
/// Carry flags preserved across death.
pub const CARRY_FLAGS: i32 = 16 | 32 | 4096 | 0x400000 | 0x40000000;
/// Tracker death means.
pub const TRACKER_MEANS: i32 = 51;
/// Tracker death health.
pub const TRACKER_HEALTH: i32 = -100;
/// Tracker death bonus damage.
pub const TRACKER_DAMAGE: i32 = 400;
/// Nuke gib threshold.
pub const NUKE_GIB: i32 = -80;
/// Nuke gib flag.
pub const NUKE_FLAG: i32 = 0x10000;
/// Coop restart delay.
pub const COOP_RESTART_DELAY: f64 = 5.0;
/// Coop respawn delay.
pub const COOP_RESPAWN_DELAY: f64 = 3.0;
/// Weapon firing record window.
pub const FIRING_WINDOW: f64 = 2.5;
/// Invisibility fade divisor.
pub const INVIS_FADE_DIVISOR: f64 = 2.0;
/// Screen blend offset.
pub const BLEND_OFFSET: f64 = 0.3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Userinfo slice to the cap.
pub fn userinfo_slice(source: &str) -> String {
    source.chars().take(USERINFO_CAP).collect()
}

/// Name slice to the cap (falling back to badinfo when empty).
pub fn name_slice(name: &str) -> String {
    let sliced: String = name.chars().take(NAME_CAP).collect();
    if sliced.is_empty() {
        "badinfo".to_string()
    } else {
        sliced
    }
}

/// FOV clamp 1..160, NaN/0 -> 0 clamped to 1.
pub fn fov(value: i32) -> i32 {
    value.clamp(FOV_MIN, FOV_MAX)
}

/// Hand: 1 left, 2 center, else right.
pub fn hand(value: i32) -> &'static str {
    match value.clamp(0, HAND_MAX) {
        1 => "left",
        2 => "center",
        _ => "right",
    }
}

/// Autoswitch: 1..3 passthrough, else 0.
pub fn autoswitch(value: i32) -> i32 {
    let clamped = value.clamp(0, AUTOSWITCH_MAX);
    if (1..=3).contains(&clamped) {
        clamped
    } else {
        0
    }
}

/// Display name: server-flagged names keep the userinfo name.
pub fn display_name(name: &str, slot: i32, server_flagged: bool) -> String {
    if server_flagged {
        name.to_string()
    } else {
        format!("##P{slot}")
    }
}

/// Initial coop lives: coopNumLives + 1.
pub fn initial_lives(coop_num_lives: i32) -> i32 {
    coop_num_lives + 1
}

/// Cloak alpha: settles at 0.1 past the fade (`p_view.cpp`), else 0.1..1 over 2s.
pub fn cloak_alpha(invisibility_until: f64, fade_until: f64, now: f64) -> Option<f64> {
    if invisibility_until <= now {
        None
    } else if fade_until <= now {
        Some(0.1)
    } else {
        Some(((fade_until - now) / INVIS_FADE_DIVISOR).clamp(0.1, 1.0))
    }
}

/// Screen blend alpha: 1 - (until - now - 0.3) clipped 0..1.
pub fn screen_blend(until: f64, now: f64) -> f64 {
    (1.0 - (until - now - BLEND_OFFSET)).clamp(0.0, 1.0)
}

/// Bob move rate by speed.
pub fn bob_move(frame: f64, speed: f64) -> f64 {
    frame
        / if speed > 210.0 {
            0.4
        } else if speed > 100.0 {
            0.8
        } else {
            1.6
        }
}

/// Carry flags mask.
pub fn carry_flags(flags: i32) -> i32 {
    flags & CARRY_FLAGS
}

/// Nuke gib flag grant.
pub fn nuke_gib(means: i32, health: i32) -> bool {
    means == 47 && health < NUKE_GIB
}

/// Coop restart deadline.
pub fn coop_restart_time(now: f64) -> f64 {
    now + COOP_RESTART_DELAY
}

/// Coop respawn deadline.
pub fn coop_respawn_time(now: f64) -> f64 {
    now + COOP_RESPAWN_DELAY
}

// ---------------------------------------------------------------------------
// Remaining live behavior (`src/content/q2/rerelease/players.ts`,
// `Q2RereleasePlayers` methods over the base `Q2Players` seams). Pure
// decision kernels only; the host owns entity mutation, inventory writes,
// traces and hook emission. Names/lines track the TS methods they serve.
// ---------------------------------------------------------------------------

/// Rerelease option defaults (`createQ2RereleaseOptions` in `types.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseOptions {
    pub coop_squad_respawn: bool,
    pub coop_instanced_items: bool,
    pub coop_lives: bool,
    pub coop_num_lives: i32,
    pub deathmatch_force_respawn: bool,
    pub deathmatch_no_fall_damage: bool,
    pub deathmatch_spawn_farthest: bool,
    pub deathmatch_force_respawn_time: f64,
    pub deathmatch_allow_exit: bool,
    pub coop_player_collision: bool,
    pub auto_save_minimum_time: f64,
}

/// Default rerelease options (TS `createQ2RereleaseOptions` defaults).
pub fn rerelease_options_default() -> RereleaseOptions {
    RereleaseOptions {
        coop_squad_respawn: true,
        coop_instanced_items: true,
        coop_lives: false,
        coop_num_lives: 2,
        deathmatch_force_respawn: false,
        deathmatch_no_fall_damage: false,
        deathmatch_spawn_farthest: true,
        deathmatch_force_respawn_time: 0.0,
        deathmatch_allow_exit: false,
        coop_player_collision: false,
        auto_save_minimum_time: 60.0,
    }
}

/// `q2UsesInstancedItems`: instanced coop items or squad respawn.
pub fn uses_instanced_items(options: &RereleaseOptions) -> bool {
    options.coop_instanced_items || options.coop_squad_respawn
}

/// Connect rejection reasons (`connect`).
pub const CONNECT_SPECTATOR_PASSWORD: &str = "Spectator password required or incorrect.";
/// Connect rejection: player password.
pub const CONNECT_PASSWORD: &str = "Password required or incorrect.";
/// Connect rejection: spectator limit.
pub const CONNECT_SPECTATOR_LIMIT: &str = "Server spectator limit is full.";
/// Speaker / bot bypass value.
pub const PASSWORD_NONE: &str = "none";

/// Spectator requested: deathmatch mode with a nonzero `spectator` value.
pub fn is_spectator_request(mode_deathmatch: bool, spectator_value: Option<&str>) -> bool {
    mode_deathmatch && spectator_value.is_some_and(|v| !v.is_empty() && v != "0")
}

/// Password check over the TS `connect` branches. Returns `Some(reason)`
/// when the attempt must be rejected, `None` when allowed.
pub fn connect_reject(
    spectator: bool,
    is_bot: bool,
    password: &str,
    spectator_password: &str,
    stored_spectator: Option<&str>,
    stored_password: Option<&str>,
    spectator_count: usize,
    max_spectators: i32,
) -> Option<String> {
    let want = if spectator {
        spectator_password
    } else {
        password
    };
    let got = if spectator {
        stored_spectator
    } else {
        stored_password
    };
    if (spectator || !is_bot) && !want.is_empty() && want != PASSWORD_NONE && got != Some(want) {
        return Some(
            if spectator {
                CONNECT_SPECTATOR_PASSWORD
            } else {
                CONNECT_PASSWORD
            }
            .to_string(),
        );
    }
    if spectator && spectator_count >= max_spectators.max(0) as usize {
        return Some(CONNECT_SPECTATOR_LIMIT.to_string());
    }
    None
}

/// `rejmsg` userinfo suffix (`\rejmsg\<reason>`).
pub fn rejmsg_userinfo(reason: &str) -> String {
    format!("\\rejmsg\\{reason}")
}

/// Weapon pickup autoswitch gate (`weaponPicked`). Returns whether the
/// host should queue the weapon as pending.
pub fn should_pick_weapon(
    auto_switch: i32,
    ammo_weapon: bool,
    ammo_insufficient: bool,
    already: bool,
    first_pick: bool,
    deathmatch: bool,
    current_is_blaster: bool,
) -> bool {
    if already || ammo_insufficient {
        return false;
    }
    if auto_switch == 3 {
        return false;
    }
    if auto_switch == 2 && ammo_weapon {
        return false;
    }
    if auto_switch == 0 && !current_is_blaster && (deathmatch || !first_pick) {
        return false;
    }
    true
}

/// `clearDeathInventory`: coop without instanced items clears via base.
pub fn clear_death_inventory(coop: bool, instanced: bool) -> bool {
    coop && !instanced
}

/// `canDropCoopStayItems`: coop with instanced items.
pub fn can_drop_coop_stay(coop: bool, instanced: bool) -> bool {
    coop && instanced
}

/// Tracker death: means with the friendly bit stripped equals 51.
pub fn death_tracker(means: i32) -> bool {
    means & !0x8000000 == TRACKER_MEANS
}

/// Damage feedback window (`recordDamage` sets `lastDamageUntil`).
pub const DAMAGE_WINDOW: f64 = 2.0;
/// Damage feedback deadline.
pub fn damage_feedback_until(now: f64) -> f64 {
    now + DAMAGE_WINDOW
}

/// Weapon firing record deadline (`recordWeaponFire`).
pub fn firing_until(now: f64) -> f64 {
    now + FIRING_WINDOW
}

/// Invisibility reveal deadline helper (host sets the fade deadline).
pub fn reveal_fade(until: f64) -> f64 {
    until
}

/// Awaiting-respawn pump: every 500ms (`beginFrame`).
pub const AWAITING_PUMP_MS: f64 = 500.0;
/// Whether the awaiting-respawn pump fires at `now`.
pub fn awaiting_pump(now: f64) -> bool {
    ((now * 1000.0).round() as i64).rem_euclid(500) == 0
}

/// Death-frame respawn gate (`deadFrame`): coop squad/lives routes to
/// `coopRespawn`; otherwise latched-button / force-respawn respawns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadFrame {
    Wait,
    Coop,
    Respawn,
}
/// Death-frame decision; `coop_gate` is squad-respawn or coop-lives.
pub fn dead_frame(
    now: f64,
    respawn_time: f64,
    coop_restart_time: f64,
    latched: i32,
    deathmatch: bool,
    force_respawn: bool,
    coop_gate: bool,
) -> DeadFrame {
    if now <= respawn_time || coop_restart_time != 0.0 {
        return DeadFrame::Wait;
    }
    if coop_gate {
        return DeadFrame::Coop;
    }
    let mask = if deathmatch { 1 } else { -1 };
    if (latched & mask) != 0 || (deathmatch && force_respawn) {
        DeadFrame::Respawn
    } else {
        DeadFrame::Wait
    }
}

/// After-client-think intermission gate: buttons only during the N64
/// non-`"*"` intermission camera hold.
pub fn intermission_buttons_only(
    intermission: bool,
    map_empty: bool,
    is_n64: bool,
    deathmatch: bool,
    camera_set: bool,
) -> bool {
    intermission && (map_empty || (is_n64 && !deathmatch && !camera_set))
}

/// End-of-unit maps contain `*`.
pub fn end_of_unit(map: &str) -> bool {
    map.contains('*')
}

/// Intermission flags (`beginRereleaseIntermission` / `checkRules`).
pub const INTERMISSION_FADE_FLAG: i32 = 32;
/// Intermission fade delay.
pub const INTERMISSION_FADE_DELAY: f64 = 1.3;
/// Intermission: flag 16 suppresses `endOfUnit`.
pub const INTERMISSION_SKIP_END: i32 = 16;
/// Intermission: flag 64 forces exit with `endOfUnit` set.
pub const INTERMISSION_EXIT_END: i32 = 64;
/// Exit-level inventory clear flag.
pub const INTERMISSION_CLEAR_FLAG: i32 = 8;

/// Intermission exit after `beginRereleaseIntermission`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntermissionExit {
    Stay,
    Exit,
}
/// Exit decision for end-of-unit vs normal maps.
pub fn intermission_exit(map_end_of_unit: bool, flags: i32, deathmatch: bool) -> IntermissionExit {
    if map_end_of_unit {
        if (flags & INTERMISSION_SKIP_END) == 0 {
            IntermissionExit::Stay
        } else if (flags & INTERMISSION_EXIT_END) != 0 && !deathmatch {
            IntermissionExit::Exit
        } else {
            IntermissionExit::Stay
        }
    } else if !deathmatch {
        IntermissionExit::Exit
    } else {
        IntermissionExit::Stay
    }
}

/// Intermission camera slot (`info_player_intermission` random-of-4).
pub const INTERMISSION_CAMERA_COUNT: usize = 4;
/// Pick the camera index `random_4 % len` (0 when un-authored).
pub fn intermission_camera_index(authored: usize, random_4: usize) -> usize {
    if authored == 0 {
        0
    } else {
        random_4 % authored
    }
}

/// Intermission fade update (`checkRules`): returns the new fade deadline
/// and whether the flag clears at this tick.
pub fn intermission_fade(flags: i32, fade_until: Option<f64>, now: f64) -> (Option<f64>, bool) {
    if (flags & INTERMISSION_FADE_FLAG) == 0 {
        (fade_until, false)
    } else if fade_until.is_none() {
        (Some(now + INTERMISSION_FADE_DELAY), false)
    } else if now < fade_until.unwrap_or(now) {
        (fade_until, false)
    } else {
        (None, true)
    }
}

/// Whether `beforeExitLevel` runs the full inventory clear.
pub fn exit_level_clears(flags: i32) -> bool {
    (flags & INTERMISSION_CLEAR_FLAG) != 0
}

/// `finishCamera` exit derivation.
pub fn finish_camera_exit(playing: bool, map: &str) -> bool {
    if playing {
        false
    } else {
        !map.is_empty() && !map.contains('*')
    }
}

/// Flashlight emission gate (`emitFlashlight`).
pub fn flashlight_enabled(flashlight: bool, playing: bool, health: f64) -> bool {
    flashlight && playing && health > 0.0
}

/// Invisibility fade on confirmed fire (`endFrame`): `lastFiringTime`
/// beyond `now + 2.4` restarts the 2s fade.
pub const INVIS_FIRE_THRESHOLD: f64 = 2.4;
/// Returns the new fade deadline when fire is confirmed.
pub fn invis_fade_on_fire(last_firing: f64, now: f64) -> Option<f64> {
    if last_firing > now + INVIS_FIRE_THRESHOLD {
        Some(now + INVIS_FADE_DIVISOR)
    } else {
        None
    }
}

/// Per-frame invisibility alpha (`endFrame`): 1 unless playing, alive and
/// invisible.
pub fn frame_alpha(
    playing: bool,
    health: f64,
    invisibility_until: f64,
    fade_until: f64,
    now: f64,
) -> f64 {
    if playing && health > 0.0 && invisibility_until > now {
        ((fade_until - now) / INVIS_FADE_DIVISOR).clamp(0.1, 1.0)
    } else {
        1.0
    }
}

/// Player collision clip bit.
pub const COLLISION_BIT: i32 = 0x40000000;
/// Coop player-collision claim gate (`endFrame`).
pub fn coop_collision_claim(
    clip_mask: i32,
    can_take_damage: bool,
    coop: bool,
    collision_enabled: bool,
) -> bool {
    coop && collision_enabled && (clip_mask & COLLISION_BIT) == 0 && can_take_damage
}

/// `putInServer` clip masks.
pub const CLIP_DEFAULT: i32 = 0x42010003;
/// Coop no-collision clip mask.
pub const CLIP_COOP: i32 = 0x2010003;
/// Clip mask for `putInServer`.
pub fn clip_mask(coop: bool, collision_enabled: bool) -> i32 {
    if coop && !collision_enabled {
        CLIP_COOP
    } else {
        CLIP_DEFAULT
    }
}

/// Selected-spawn z nudge (deathmatch +10, else +1).
pub fn spawn_z_offset(deathmatch: bool) -> f64 {
    if deathmatch {
        10.0
    } else {
        1.0
    }
}

/// Respawn timeout after a failed spawn (`putInServer`).
pub const RESPAWN_TIMEOUT: f64 = 3.0;
/// Respawn timeout deadline.
pub fn awaiting_timeout(now: f64) -> f64 {
    now + RESPAWN_TIMEOUT
}

/// Nuke key for the `rboss` map.
pub const NUKE_MAP: &str = "rboss";
/// Nuke key item.
pub const NUKE_ITEM: &str = "q2:key_nuke";
/// Whether the host gives the nuke key after spawn.
pub fn gives_nuke(map_name: &str, deathmatch: bool, use_q2_inventory: bool) -> bool {
    map_name.eq_ignore_ascii_case(NUKE_MAP) && !deathmatch && use_q2_inventory
}

/// Post-respawn hold and event (`postRespawn`).
pub const POST_RESPAWN_HOLD_MS: i32 = 112;
/// Post-respawn event name.
pub const POST_RESPAWN_EVENT: &str = "q2:player-teleport";

/// Respawn singleplayer gate (`respawn` emits `load-menu`).
pub fn respawn_is_singleplayer(singleplayer: bool) -> bool {
    singleplayer
}

/// Coop respawn states (`Q2CoopRespawnState` in `types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopRespawnState {
    None,
    InCombat,
    BadArea,
    Blocked,
    Waiting,
    NoLives,
}
/// Coop respawn gate (`coopRespawn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopGate {
    Respawn,
    Spectate,
    NoLives,
}
/// Coop respawn decision: lives-out beats squad-waiting.
pub fn coop_respawn_gate(
    coop_lives: bool,
    lives: i32,
    squad_respawn: bool,
    any_alive: bool,
    has_target: bool,
) -> CoopGate {
    if coop_lives && lives == 0 {
        return CoopGate::NoLives;
    }
    if squad_respawn && any_alive && !has_target {
        return CoopGate::Spectate;
    }
    CoopGate::Respawn
}

/// Squad candidate verdict (`squadTarget`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SquadVerdict {
    Ok,
    InCombat,
    BadArea,
    Blocked,
}
/// Squad candidate gate over the TS checks in order.
pub fn squad_candidate(
    last_damage_until: f64,
    monsters_searching_self: bool,
    searching_global: bool,
    firing_until: f64,
    now: f64,
    grounded: bool,
    water_level: i32,
    spot_found: bool,
) -> SquadVerdict {
    if last_damage_until >= now
        || monsters_searching_self
        || (searching_global && firing_until >= now)
    {
        return SquadVerdict::InCombat;
    }
    if !grounded || water_level >= 3 {
        return SquadVerdict::BadArea;
    }
    if !spot_found {
        return SquadVerdict::Blocked;
    }
    SquadVerdict::Ok
}

/// `findRespawnSpot` trace mask and probe constants.
pub const RESPAWN_MASK: i32 = 0x201001b;
/// Respawn yaw sweep.
pub const RESPAWN_YAWS: [f64; 5] = [0.0, 90.0, 45.0, -45.0, -90.0];
/// Respawn vertical probes.
pub const RESPAWN_UP: f64 = 128.0;
/// Respawn back probe.
pub const RESPAWN_BACK: f64 = 128.0;
/// Respawn floor probe.
pub const RESPAWN_FLOOR: f64 = 512.0;
/// Respawn contents gates.
pub const RESPAWN_CONTENTS: i32 = 24;
/// Respawn low-ceiling gate.
pub const RESPAWN_CEILING: i32 = 56;
/// Respawn floor-normal gate.
pub const RESPAWN_NORMAL_Z: f64 = 0.7;
/// Respawn height gates.
pub const RESPAWN_HEIGHT_MAX: f64 = 72.0;
/// Respawn long-height gate.
pub const RESPAWN_HEIGHT_FAR: f64 = 18.0;
/// Floor-normal gate.
pub fn respawn_floor_ok(normal_z: f64) -> bool {
    normal_z >= RESPAWN_NORMAL_Z
}
/// Height gates.
pub fn respawn_height_ok(height: f64) -> bool {
    height <= RESPAWN_HEIGHT_MAX
}

/// Bob gate (`updateBob`): below 5 u/s the bob resets; grounded advances
/// through [`bob_move`].
pub const BOB_MIN_SPEED: f64 = 5.0;
/// Whether bob advances this frame.
pub fn bob_advances(speed: f64, grounded: bool) -> bool {
    speed >= BOB_MIN_SPEED && grounded
}

/// View blend during intermission fade (`buildView`).
pub fn build_view_blend(fade_until: Option<f64>, now: f64) -> Option<f64> {
    fade_until.map(|until| screen_blend(until, now))
}

/// `help` client-command gate (`clientCommand`): non-deathmatch with an
/// extension handler.
pub fn help_command(command: &str, deathmatch: bool, has_extension: bool) -> bool {
    command.eq_ignore_ascii_case("help") && !deathmatch && has_extension
}

/// Coop lose centerprint.
pub const COOP_LOSE_PRINT: &str = "$g_coop_lose";

/// `recordDeath` all-dead check (healths + lives + kill box).
pub fn coop_all_dead(
    healths: &[f64],
    lives: &[i32],
    deadly_kill_box: bool,
    coop_lives: bool,
) -> bool {
    healths.iter().all(|h| *h <= 0.0)
        && (deadly_kill_box || !coop_lives || lives.iter().all(|l| *l <= 0))
}

/// `recordDeath` coop respawn delay after a survivor exists.
pub fn coop_respawn_deadline(now: f64) -> f64 {
    now + COOP_RESPAWN_DELAY
}

// ---------------------------------------------------------------------------
// Live sequencing (`players.ts` `Q2RereleasePlayers` wiring over the
// base seams, plus the `Q2RereleasePlayerExtension` callbacks consumed
// by `goals.ts`). Kernels above are the pure decisions; this layer owns
// the mutation order and the extension dispatch. Entity/inventory/hook
// writes stay host-owned; values arrive as inputs.
// ---------------------------------------------------------------------------

/// Extension callback (`Q2RereleasePlayerExtension`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionCallback {
    Admitted,
    BeginPlayerFrame,
    EndPlayerFrame,
    Spawned,
    BeforeLevelChange,
    EndOfUnit,
    LeaveUnit,
    Help,
}

/// Callbacks fired by `attach` (`extension.admitted`).
pub fn attach_extension_callbacks(has_extension: bool) -> Vec<ExtensionCallback> {
    if has_extension {
        vec![ExtensionCallback::Admitted]
    } else {
        Vec::new()
    }
}

/// Callbacks fired by `endFrame` in order (`beginPlayerFrame`,
/// super call, `endPlayerFrame`).
pub fn end_frame_extension_callbacks(has_extension: bool) -> Vec<ExtensionCallback> {
    if has_extension {
        vec![
            ExtensionCallback::BeginPlayerFrame,
            ExtensionCallback::EndPlayerFrame,
        ]
    } else {
        Vec::new()
    }
}

/// Callbacks fired by `putInServer` and the dead-restore path
/// (`extension.spawned`).
pub fn spawned_extension_callbacks(has_extension: bool) -> Vec<ExtensionCallback> {
    if has_extension {
        vec![ExtensionCallback::Spawned]
    } else {
        Vec::new()
    }
}

/// Intermission entry callbacks: `beforeLevelChange` always fires (when
/// an extension exists); `endOfUnit` fires for a `*` map unless flag 16
/// is set, or exits outright with flag 64 outside deathmatch (see
/// [`intermission_exit`]).
pub fn intermission_extension_callbacks(
    map_end_of_unit: bool,
    flags: i32,
    deathmatch: bool,
    has_extension: bool,
) -> (Vec<ExtensionCallback>, IntermissionExit) {
    let mut callbacks = if has_extension {
        vec![ExtensionCallback::BeforeLevelChange]
    } else {
        Vec::new()
    };
    if map_end_of_unit && (flags & INTERMISSION_SKIP_END) == 0 && has_extension {
        callbacks.push(ExtensionCallback::EndOfUnit);
    }
    let exit = intermission_exit(map_end_of_unit, flags, deathmatch);
    (callbacks, exit)
}

/// Callbacks fired by `beforeExitLevel`: `leaveUnit` on `*` maps.
pub fn exit_level_extension_callbacks(
    map_end_of_unit: bool,
    has_extension: bool,
) -> Vec<ExtensionCallback> {
    if map_end_of_unit && has_extension {
        vec![ExtensionCallback::LeaveUnit]
    } else {
        Vec::new()
    }
}

/// `clientCommand` help routing: non-deathmatch `help` with an
/// extension installed (`help_command` gate) routes to the extension.
pub fn help_extension_routed(command: &str, deathmatch: bool, has_extension: bool) -> bool {
    help_command(command, deathmatch, has_extension)
}

/// End-frame inputs (`endFrame` after the super call).
#[derive(Clone, Debug, PartialEq)]
pub struct EndFrameInputs {
    pub playing: bool,
    pub health: f64,
    pub invisibility_until: f64,
    pub fade_until: f64,
    pub last_firing: f64,
    pub now: f64,
    pub flashlight: bool,
    pub clip_mask: i32,
    pub can_take_damage: bool,
    pub coop: bool,
    pub collision_enabled: bool,
    /// Host trace result: `!startSolid && !allSolid`.
    pub trace_clear: bool,
}

/// End-frame outcome: fade write, alpha, flashlight gate, and the
/// collision-claim bit the host applies.
#[derive(Clone, Debug, PartialEq)]
pub struct EndFrameOutcome {
    pub new_fade_until: Option<f64>,
    pub alpha: f64,
    pub flashlight_enabled: bool,
    pub claim_collision: bool,
}

/// Port of the `endFrame` rerelease tail (extension begin/end ordering
/// is [`end_frame_extension_callbacks`]).
pub fn end_frame(inputs: &EndFrameInputs) -> EndFrameOutcome {
    EndFrameOutcome {
        new_fade_until: invis_fade_on_fire(inputs.last_firing, inputs.now),
        alpha: frame_alpha(
            inputs.playing,
            inputs.health,
            inputs.invisibility_until,
            inputs.fade_until,
            inputs.now,
        ),
        flashlight_enabled: flashlight_enabled(inputs.flashlight, inputs.playing, inputs.health),
        claim_collision: inputs.playing
            && coop_collision_claim(
                inputs.clip_mask,
                inputs.can_take_damage,
                inputs.coop,
                inputs.collision_enabled,
            )
            && inputs.trace_clear,
    }
}

/// `putInServer` outcome: awaiting-spawn camera hold or proceeding to
/// the base placement, with the selected-spawn z nudge and the clip
/// mask the host applies.
#[derive(Clone, Debug, PartialEq)]
pub enum PutInServerOutcome {
    /// No spot: camera hold; the host sets the awaiting timeout
    /// ([`awaiting_timeout`]) unless already awaiting.
    WaitingSpawn { set_timeout: bool },
    /// Proceed: the host applies `clip_mask`, the base placement, and
    /// the nuke key when [`gives_nuke`] holds.
    Proceed { clip_mask: i32, was_waiting: bool },
}

/// Port of the `putInServer` selection gate. `spot` reports whether
/// `selectQ2RereleaseSpawn` returned a spot (the host already folds
/// the awaiting-timeout `force` into that result), `awaiting` the
/// prior awaiting flag.
pub fn put_in_server(
    spot: bool,
    squad_spawn: bool,
    singleplayer: bool,
    awaiting: bool,
    coop: bool,
    collision_enabled: bool,
) -> PutInServerOutcome {
    if !squad_spawn && !spot && !singleplayer {
        return PutInServerOutcome::WaitingSpawn {
            set_timeout: !awaiting,
        };
    }
    PutInServerOutcome::Proceed {
        clip_mask: clip_mask(coop, collision_enabled),
        was_waiting: awaiting,
    }
}

/// Selected-spawn placement (`putInServer`): origin z nudge
/// ([`spawn_z_offset`]) with the pitch-third angles rule, plus the
/// landmark landing velocity and whether the spawn arrived by landmark
/// (`placeQ2Landmark`: zero velocity, `false` for a plain spot).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedSpawnPlacement {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub from_landmark: bool,
}

/// Port of the `selectedSpawns.set` placement shape (plain spot).
pub fn selected_spawn(
    origin: [f64; 3],
    angles: [f64; 3],
    deathmatch: bool,
) -> SelectedSpawnPlacement {
    SelectedSpawnPlacement {
        origin: [origin[0], origin[1], origin[2] + spawn_z_offset(deathmatch)],
        angles: [angles[0] / 3.0, angles[1], angles[2]],
        velocity: [0.0, 0.0, 0.0],
        from_landmark: false,
    }
}

/// Port of the `selectedSpawns.set` placement shape with a landmark
/// landing (`placed` non-null: its velocity rides along and the spawn
/// counts as `fromLandmark`).
pub fn selected_spawn_placed(
    origin: [f64; 3],
    angles: [f64; 3],
    velocity: [f64; 3],
    from_landmark: bool,
    deathmatch: bool,
) -> SelectedSpawnPlacement {
    SelectedSpawnPlacement {
        origin: [origin[0], origin[1], origin[2] + spawn_z_offset(deathmatch)],
        angles: [angles[0] / 3.0, angles[1], angles[2]],
        velocity,
        from_landmark,
    }
}

/// `respawn` outcome: singleplayer emits `load-menu`; otherwise the
/// body-queue copy runs and `putInServer` proceeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RespawnOutcome {
    LoadMenu,
    PutInServer,
}

/// Port of the `respawn` gate ([`respawn_is_singleplayer`]).
pub fn respawn_outcome(singleplayer: bool) -> RespawnOutcome {
    if respawn_is_singleplayer(singleplayer) {
        RespawnOutcome::LoadMenu
    } else {
        RespawnOutcome::PutInServer
    }
}

/// `postRespawn` hold ([`POST_RESPAWN_HOLD_MS`], event
/// [`POST_RESPAWN_EVENT`]): the host skips the teleport hold while the
/// server flag 1 is set.
pub fn post_respawn_hold(server_flag1: bool) -> bool {
    !server_flag1
}

/// Coop respawn outcome (`coopRespawn`): respawn the player, or hold in
/// `waiting` spectate (or `no-lives`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopRespawnOutcome {
    Respawn,
    SpectateWaiting,
    NoLives,
}

/// `Q2CoopRespawnState` event label.
pub fn coop_respawn_state_label(state: CoopRespawnState) -> &'static str {
    match state {
        CoopRespawnState::None => "none",
        CoopRespawnState::InCombat => "in-combat",
        CoopRespawnState::BadArea => "bad-area",
        CoopRespawnState::Blocked => "blocked",
        CoopRespawnState::Waiting => "waiting",
        CoopRespawnState::NoLives => "no-lives",
    }
}

/// Port of the `coopRespawn` gate over [`coop_respawn_gate`]: a
/// `Spectate` verdict leaves the player in `waiting` (the squad-target
/// state was already stored by the host scan via [`squad_candidate`]).
pub fn coop_respawn_outcome(
    coop_lives: bool,
    lives: i32,
    squad_respawn: bool,
    any_alive: bool,
    has_target: bool,
) -> CoopRespawnOutcome {
    match coop_respawn_gate(coop_lives, lives, squad_respawn, any_alive, has_target) {
        CoopGate::Respawn => CoopRespawnOutcome::Respawn,
        CoopGate::Spectate => CoopRespawnOutcome::SpectateWaiting,
        CoopGate::NoLives => CoopRespawnOutcome::NoLives,
    }
}

/// `recordDeath` outcome: the respawn/restart deadlines, the coop
/// lives decrement (when coop-lives counts), and the instanced-items
/// coop carry health fix. Debug printing of the lives-out event is
/// host-owned.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDeathOutcome {
    pub lives: i32,
    pub coop_lose_print: bool,
    /// Set when a survivor exists after the decrement.
    pub respawn_time: Option<f64>,
    /// Set when every player is dead.
    pub coop_restart_time: Option<f64>,
    /// Set when the instanced-items coop carry must be rewritten with
    /// the dying entity's max health (`coopRespawn` fix).
    pub fix_coop_carry: bool,
}

/// Port of the `recordDeath` coop/deathmatch routing. `healths`/
/// `lives_slice` are the per-player slices in host player order; `dying`
/// is the dying player's slot. The all-dead check reads the dying
/// player's post-decrement lives, exactly as TS stores `extra.lives`
/// before the host scan.
pub fn record_death(
    deathmatch: bool,
    force_respawn_time: f64,
    coop: bool,
    coop_lives: bool,
    squad_respawn: bool,
    instanced: bool,
    lives: i32,
    healths: &[f64],
    lives_slice: &[i32],
    dying: usize,
    deadly_kill_box: bool,
    now: f64,
) -> RecordDeathOutcome {
    let mut outcome = RecordDeathOutcome {
        lives,
        coop_lose_print: false,
        respawn_time: None,
        coop_restart_time: None,
        fix_coop_carry: coop && instanced,
    };
    if deathmatch && force_respawn_time != 0.0 {
        outcome.respawn_time = Some(now + force_respawn_time);
    }
    let coop_gate = coop && (squad_respawn || coop_lives);
    if coop_gate && coop_lives && outcome.lives != 0 {
        outcome.lives -= 1;
    }
    if coop_gate {
        let mut patched: Vec<i32> = lives_slice.to_vec();
        if let Some(slot) = patched.get_mut(dying) {
            *slot = outcome.lives;
        }
        let all_dead = coop_all_dead(healths, &patched, deadly_kill_box, coop_lives);
        if all_dead {
            outcome.coop_restart_time = Some(coop_restart_time(now));
            outcome.coop_lose_print = true;
        } else {
            outcome.respawn_time = Some(coop_respawn_deadline(now));
        }
    }
    outcome
}

// ---------------------------------------------------------------------------
// Live execution (`players.ts` `Q2RereleasePlayers` enter / update / pickup
// over the base seams): per-player state machine mirroring
// `Q2RereleasePlayerState` (`types.ts`). Every decision delegates to the
// kernels above; the host owns entity mutation, traces and emission.
// ---------------------------------------------------------------------------

/// Per-player live state (`Q2RereleasePlayerState` field subset the
/// execute kernels read and write).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerMachine {
    /// `spawned`.
    pub spawned: bool,
    /// `invisibilityUntil`.
    pub invisibility_until: f64,
    /// `invisibilityFadeUntil`.
    pub invisibility_fade_until: f64,
    /// `lastDamageUntil`.
    pub last_damage_until: f64,
    /// `lastFiringUntil`.
    pub last_firing_until: f64,
    /// `lives`.
    pub lives: i32,
    /// `coopRespawnState`.
    pub coop_respawn_state: CoopRespawnState,
    /// `flashlight`.
    pub flashlight: bool,
    /// `bobSkip`.
    pub bob_skip: bool,
    /// `autoSwitch`.
    pub auto_switch: i32,
    /// `autoShield`.
    pub auto_shield: i32,
    /// `dogtag`.
    pub dogtag: String,
    /// `windSoundTime`.
    pub wind_sound_time: f64,
    /// `awaitingRespawn`.
    pub awaiting_respawn: bool,
    /// `respawnTimeout`.
    pub respawn_timeout: f64,
    /// `impactDelta`.
    pub impact_delta: f64,
    /// `onLadder`.
    pub on_ladder: bool,
    /// Queued pending weapon (`weaponPicked`).
    pub pending_weapon: Option<String>,
    /// Current weapon name (`"blaster"` default).
    pub weapon: String,
    /// Accumulated view bob (`bobTime` / `bobMove` output pair).
    pub bob_move: f64,
    pub bob_time: f64,
    /// Host `respawnTime` / module `coopRestartTime` for `deadFrame`.
    pub respawn_time: f64,
    pub coop_restart_time: f64,
    /// `Q2PlayerState` water/fall fields for `worldEffects`/`falling`
    /// execution (`q2_rerelease_environment` kernels). The host owns the
    /// sound/noise/damage legs; this struct keeps the per-player
    /// `RereleaseEffectsState` for `afterClientThink` + `endFrame`.
    pub effects: RereleaseEffectsState,
    /// `grappleReleasedUntil` (`Q2RereleasePlayerState`).
    pub grapple_released_until: f64,
    /// `grappleAttached`.
    pub grapple_attached: bool,
    /// `fallValue` (`Q2PlayerState`).
    pub fall_value: f64,
    /// `fallTime`.
    pub fall_time: f64,
    /// `landmarkFreeFall`.
    pub landmark_free_fall: bool,
    /// `landmarkNoiseTime`.
    pub landmark_noise_time: f64,
    /// `event` (`Q2PlayerState.event` for fall/footstep events).
    pub event: String,
}

impl Default for PlayerMachine {
    fn default() -> Self {
        PlayerMachine {
            spawned: false,
            invisibility_until: 0.0,
            invisibility_fade_until: 0.0,
            last_damage_until: 0.0,
            last_firing_until: 0.0,
            lives: 0,
            coop_respawn_state: CoopRespawnState::None,
            flashlight: false,
            bob_skip: false,
            auto_switch: 0,
            auto_shield: -1,
            dogtag: String::new(),
            wind_sound_time: 0.0,
            awaiting_respawn: false,
            respawn_timeout: 0.0,
            impact_delta: 0.0,
            on_ladder: false,
            pending_weapon: None,
            weapon: "blaster".to_string(),
            bob_move: 0.0,
            bob_time: 0.0,
            respawn_time: 0.0,
            coop_restart_time: 0.0,
            effects: RereleaseEffectsState::default(),
            grapple_released_until: 0.0,
            grapple_attached: false,
            fall_value: 0.0,
            fall_time: 0.0,
            landmark_free_fall: false,
            landmark_noise_time: 0.0,
            event: String::new(),
        }
    }
}

/// Per-frame update outcome (`endFrame` tail + `updateBob`).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameOutcome {
    /// Alpha emitted for this frame.
    pub alpha: f64,
    /// Whether the host emits the flashlight event.
    pub flashlight_enabled: bool,
    /// Whether the coop collision claim is applied.
    pub claim_collision: bool,
}

impl PlayerMachine {
    /// `attach` enter leg: coop-lives initial lives (else 0).
    pub fn enter(&mut self, coop: bool, coop_lives: bool, coop_num_lives: i32) {
        if coop && coop_lives {
            self.lives = initial_lives(coop_num_lives);
        } else {
            self.lives = 0;
        }
    }

    /// `userinfoChanged` leg: bob-skip, autoswitch, autoshield, dogtag.
    pub fn apply_userinfo(
        &mut self,
        bobskip_starts_1: bool,
        autoswitch_raw: i32,
        autoshield_present: bool,
        autoshield: i32,
        dogtag: &str,
    ) {
        self.bob_skip = bobskip_starts_1;
        self.auto_switch = autoswitch(autoswitch_raw);
        self.auto_shield = if autoshield_present { autoshield } else { -1 };
        self.dogtag = dogtag.to_string();
    }

    /// `weaponPicked` leg: queue the pending weapon when the
    /// autoswitch gate ([`should_pick_weapon`]) allows.
    pub fn pick_weapon(
        &mut self,
        ammo_weapon: bool,
        ammo_insufficient: bool,
        already: bool,
        first_pick: bool,
        deathmatch: bool,
        picked: &str,
    ) -> bool {
        let queue = should_pick_weapon(
            self.auto_switch,
            ammo_weapon,
            ammo_insufficient,
            already,
            first_pick,
            deathmatch,
            self.weapon == "blaster",
        );
        if queue {
            self.pending_weapon = Some(picked.to_string());
        }
        queue
    }

    /// `recordDamage` leg: q2 feedback without reaction death opens
    /// the damage window.
    pub fn record_damage(&mut self, now: f64, q2_feedback: bool, reaction_death: bool) {
        if q2_feedback && !reaction_death {
            self.last_damage_until = damage_feedback_until(now);
        }
    }

    /// `recordWeaponFire` leg.
    pub fn record_fire(&mut self, now: f64) {
        self.last_firing_until = firing_until(now);
    }

    /// `revealInvisibility` leg.
    pub fn reveal(&mut self, until: f64) {
        self.invisibility_fade_until = reveal_fade(until);
    }

    /// `cloakAlpha` over the stored deadlines.
    pub fn cloak_alpha(&self, now: f64) -> Option<f64> {
        cloak_alpha(self.invisibility_until, self.invisibility_fade_until, now)
    }

    /// `movementImpact` leg.
    pub fn movement_impact(&mut self, impact_delta: f64, on_ladder: bool) {
        self.impact_delta = impact_delta;
        self.on_ladder = on_ladder;
    }

    /// `updateBob`: below 5 u/s the bob resets; grounded advances
    /// through [`bob_move`]; the frame always accumulates `bobTime`.
    pub fn update_bob(&mut self, speed: f64, grounded: bool, frame_seconds: f64) {
        if speed < BOB_MIN_SPEED {
            self.bob_move = 0.0;
            self.bob_time = 0.0;
        } else if bob_advances(speed, grounded) {
            self.bob_move = frame_seconds
                / if speed > 210.0 {
                    0.4
                } else if speed > 100.0 {
                    0.8
                } else {
                    1.6
                };
        }
        self.bob_time += self.bob_move;
    }

    /// `endFrame` tail over stored state: fade rewrite on confirmed
    /// fire, alpha, flashlight gate, and the coop collision claim.
    /// `weapon_last_firing` is the weapons-module `lastFiringTime`
    /// (not the `recordWeaponFire` extra deadline): only weapons-module
    /// shots restart the invisibility fade.
    pub fn update_frame(
        &mut self,
        playing: bool,
        health: f64,
        flashlight: bool,
        clip_mask: i32,
        can_take_damage: bool,
        coop: bool,
        collision_enabled: bool,
        trace_clear: bool,
        weapon_last_firing: f64,
        now: f64,
    ) -> FrameOutcome {
        if let Some(fade) = invis_fade_on_fire(weapon_last_firing, now) {
            self.invisibility_fade_until = fade;
        }
        FrameOutcome {
            alpha: frame_alpha(
                playing,
                health,
                self.invisibility_until,
                self.invisibility_fade_until,
                now,
            ),
            flashlight_enabled: flashlight_enabled(flashlight, playing, health),
            claim_collision: playing
                && coop_collision_claim(clip_mask, can_take_damage, coop, collision_enabled)
                && trace_clear,
        }
    }

    /// `beginFrame` awaiting-respawn pump gate (500ms).
    pub fn awaiting_pump(&self, now: f64) -> bool {
        self.awaiting_respawn && awaiting_pump(now)
    }

    /// `deadFrame` decision over the stored respawn deadlines.
    pub fn dead_frame(
        &self,
        now: f64,
        latched: i32,
        deathmatch: bool,
        force_respawn: bool,
        coop_gate: bool,
    ) -> DeadFrame {
        dead_frame(
            now,
            self.respawn_time,
            self.coop_restart_time,
            latched,
            deathmatch,
            force_respawn,
            coop_gate,
        )
    }

    /// `recordDeath` coop-lives decrement leg.
    pub fn die(&mut self, coop: bool, coop_lives: bool) -> i32 {
        if coop && coop_lives && self.lives != 0 {
            self.lives -= 1;
        }
        self.lives
    }

    /// `worldEffects` application (`Q2RereleasePlayers.worldEffects`
    /// override -> `q2RereleaseWorldEffects(context, extra)`).
    /// Bridges the stored [`RereleaseEffectsState`] through
    /// `crate::q2_rerelease_environment::q2_rerelease_world_effects`.
    /// The host supplies water/powerup/health/time inputs and executes the
    /// returned sound/noise/damage events (`crate::q2_environment` or
    /// the pure `RereleaseEnvEvent` list) — sound, noise, and environment
    /// damage emission needs an external `Q2WorldEffectsHost`-like trait
    /// (see module note below).
    pub fn apply_world_effects(
        &mut self,
        inputs: &RereleaseEffectsInputs,
    ) -> Vec<RereleaseEnvEvent> {
        q2_rerelease_world_effects(&mut self.effects, inputs)
    }

    /// `fallingDamage` application (`q2RereleaseFallingDamage`).
    /// Consumes the pmove `movementImpact` pair, runs the grapple/water/
    /// dead gates, the landmark cap, and the footstep/short/heavy branches
    /// via `crate::q2_rerelease_environment::q2_rerelease_falling_damage`.
    /// The host owns sound, noise, and environment damage; this method
    /// owns the impact/bob/event state bookkeeping and returns the full
    /// [`RereleaseFallingOutcome`] (including the fall damage `(amount,
    /// 22)` and pain-debounce). External legs needing a host trait:
    /// `game.sound`, `hooks.noise`, and `environmentDamage` — the
    /// caller executes them from the returned outcome.
    pub fn apply_falling_damage(
        &mut self,
        dead: bool,
        noclip: bool,
        spectator: bool,
        health: f64,
        water_level: i32,
        deathmatch: bool,
        deathmatch_no_fall_damage: bool,
        now: f64,
        frame_seconds: f64,
    ) -> RereleaseFallingOutcome {
        let inputs = RereleaseFallingInputs {
            impact_delta: self.impact_delta,
            water_level,
            dead,
            noclip,
            spectator,
            health,
            grapple_released_until: self.grapple_released_until,
            grapple_attached: self.grapple_attached,
            landmark_free_fall: self.landmark_free_fall,
            on_ladder: self.on_ladder,
            deathmatch_no_fall_damage,
            mode_deathmatch: deathmatch,
            now,
            frame_seconds,
            prev_fall_value: self.fall_value,
            prev_fall_time: self.fall_time,
        };
        let outcome = q2_rerelease_falling_damage(&inputs);
        // Consume the impact (TS `extra.impactDelta = 0` after the
        // gates). The kernel reports `consumed_impact`; we clear the
        // stored pair so a second call without a new `movementImpact`
        // sees zero impact. `onLadder` is left as stored until the next
        // `movementImpact` overwrites it.
        self.impact_delta = 0.0;
        if outcome.bob_reset {
            self.bob_time = 0.0;
            self.bob_move = 0.0;
        }
        self.fall_value = outcome.fall_value;
        self.fall_time = outcome.fall_time;
        self.landmark_free_fall = outcome.landmark_free_fall;
        if let Some(t) = outcome.landmark_noise_time {
            self.landmark_noise_time = t;
        }
        if let Some(t) = outcome.pain_debounce {
            self.effects.pain_debounce = t;
        }
        if let Some(ev) = outcome.event {
            self.event = ev.to_string();
        }
        outcome
    }

    /// `death` tracker leg: tracker means rewrite to health -100
    /// with bonus damage (host applies the writes).
    pub fn tracker_death(&self, means: i32) -> bool {
        death_tracker(means)
    }
}

// ---------------------------------------------------------------------------
// Director layer (`players.ts` `Q2RereleasePlayers` spawn / update /
// client orchestration over the base `Q2Players` seams and the
// `Q2RereleasePlayerExtension` callbacks). Kernels above; the director
// owns module state and mutation order. Entity/inventory/hook writes
// and traces stay host-owned; plans carry the decision.
// ---------------------------------------------------------------------------

/// Host seam extending the base player host with rerelease reads.
/// Trace/inventory/combat writes stay host-owned (see module docs).
pub trait RereleasePlayersHost: Q2PlayersLiveHost {
    fn players(&self) -> Vec<u32> {
        Vec::new()
    }
    fn health(&self, _actor: u32) -> Option<f64> {
        None
    }
    fn is_n64(&self) -> bool {
        false
    }
    fn map_name(&self) -> String {
        String::new()
    }
    fn instagib(&self) -> bool {
        false
    }
}

/// rerelease spawn module passthrough (`spawn` override).
pub fn rerelease_spawn(classname: &str, mode: &str, is_n64: bool) -> RereleaseSpawnDispatch {
    rerelease_spawn_dispatch(classname, mode, is_n64)
}

/// Merged callback table (`callbacks` getter): base player callbacks plus
/// the rerelease spawns think (`rr.info_player_start_drop`).
pub fn rerelease_callbacks() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = PLAYER_CALLBACKS.to_vec();
    out.push(START_DROP_THINK);
    out
}

/// `connect` plan (`connect` override).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveConnect {
    pub allowed: bool,
    pub userinfo: String,
    pub reason: String,
}

/// Full `connect` userinfo rebuild (`\rejmsg\<reason>` suffix).
pub fn connect_userinfo(userinfo: &str, reason: &str) -> String {
    let info = q2_userinfo(userinfo);
    let mut pairs: Vec<(String, String)> =
        info.into_iter().filter(|(k, _)| k != "rejmsg").collect();
    pairs.push(("rejmsg".to_string(), reason.to_string()));
    pairs
        .iter()
        .map(|(k, v)| format!("\\{}\\{}", k, v))
        .collect::<Vec<_>>()
        .join("")
}

/// `connect` decision over [`connect_reject`] (bot bypass + spectator
/// limit). `mode_deathmatch` is `game.options.mode == "deathmatch"`.
pub fn live_connect(
    mode_deathmatch: bool,
    userinfo: &str,
    is_bot: bool,
    password: &str,
    spectator_password: &str,
    spectator_count: usize,
    max_spectators: i32,
) -> LiveConnect {
    let info = q2_userinfo(userinfo);
    let spectator = is_spectator_request(mode_deathmatch, userinfo_get(&info, "spectator"));
    let reason = connect_reject(
        spectator,
        is_bot,
        password,
        spectator_password,
        userinfo_get(&info, "spectator"),
        userinfo_get(&info, "password"),
        spectator_count,
        max_spectators,
    );
    match reason {
        None => LiveConnect {
            allowed: true,
            userinfo: userinfo.to_string(),
            reason: String::new(),
        },
        Some(r) => LiveConnect {
            userinfo: connect_userinfo(userinfo, &r),
            allowed: false,
            reason: r,
        },
    }
}

/// `attach` plan (`attach` override): lives init, autoshield flag, save
/// legs. Inventory/combat/entity writes are host actions.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveAdmission {
    pub lives: i32,
    pub set_autoshield_flag: bool,
    pub callbacks: Vec<ExtensionCallback>,
    pub grant_coop_respawn: bool,
}

/// `attach` decision over [`initial_lives`] and the extension seam.
/// `auto_shield` is the machine `autoShield` after userinfo parse;
/// `>= 0` sets entity flag `0x40000000` (host write).
pub fn live_attach(
    coop: bool,
    coop_lives: bool,
    coop_num_lives: i32,
    has_extension: bool,
    auto_shield: i32,
) -> LiveAdmission {
    let lives = if coop && coop_lives {
        initial_lives(coop_num_lives)
    } else {
        0
    };
    LiveAdmission {
        lives,
        set_autoshield_flag: auto_shield >= 0,
        callbacks: attach_extension_callbacks(has_extension),
        grant_coop_respawn: true,
    }
}

/// `userinfoChanged` plan (`userinfoChanged` override).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveUserinfo {
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub requested_spectator: bool,
    pub fov: i32,
    pub hand: String,
    pub display_name: String,
    pub bob_skip: bool,
    pub auto_switch: i32,
    pub auto_shield: i32,
    pub dogtag: String,
}

/// `userinfoChanged` decision: slice, parse, clamp, emit gate.
/// `slot` and `server_flagged` (flag bit 16) feed [`display_name`].
/// Host emits `userinfo` + `player-dogtag` hook events.
pub fn live_userinfo(
    source: &str,
    mode_deathmatch: bool,
    slot: i32,
    server_flagged: bool,
) -> LiveUserinfo {
    let userinfo = userinfo_slice(source);
    let info = q2_userinfo(&userinfo);
    let name = name_slice(userinfo_get(&info, "name").unwrap_or(""));
    let skin = userinfo_get(&info, "skin")
        .unwrap_or("male/grunt")
        .to_string();
    let requested_spectator =
        is_spectator_request(mode_deathmatch, userinfo_get(&info, "spectator"));
    let fov = fov(info_number(userinfo_get(&info, "fov")));
    let hand = hand(info_number(userinfo_get(&info, "hand"))).to_string();
    let display = display_name(&name, slot, server_flagged);
    let bob_skip = userinfo_get(&info, "bobskip").is_some_and(|v| v.starts_with('1'));
    let auto_switch = autoswitch(info_number(userinfo_get(&info, "autoswitch")));
    let auto_shield = if info.iter().any(|(k, _)| k == "autoshield") {
        info_number(userinfo_get(&info, "autoshield"))
    } else {
        -1
    };
    let dogtag = userinfo_get(&info, "dogtag").unwrap_or("").to_string();
    LiveUserinfo {
        userinfo,
        name,
        skin,
        requested_spectator,
        fov,
        hand,
        display_name: display,
        bob_skip,
        auto_switch,
        auto_shield,
        dogtag,
    }
}

/// `death` plan (`death` override): tracker rewrite + nuke gib flag.
/// Host applies health writes and calls the base death.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveDeath {
    pub tracker: bool,
    pub set_health: Option<i32>,
    pub bonus_damage: Option<i32>,
    pub gib_flag: bool,
}

/// `death` decision: means with the friendly bit stripped.
pub fn live_death(means: i32, health: i32) -> LiveDeath {
    let stripped = means & !0x8000000;
    let tracker = death_tracker(means);
    let gib_flag = nuke_gib(stripped, health);
    if tracker {
        LiveDeath {
            tracker: true,
            set_health: Some(TRACKER_HEALTH),
            bonus_damage: Some(TRACKER_DAMAGE),
            gib_flag,
        }
    } else {
        LiveDeath {
            tracker: false,
            set_health: None,
            bonus_damage: None,
            gib_flag,
        }
    }
}

/// `saveCarry` flag mask (`saveCarry` override).
pub fn live_save_carry(flags: i32) -> i32 {
    carry_flags(flags)
}

/// `restoreCarry` dead-reset plan (`restoreCarry` override).
/// Host clears inventory, resets health/armor/weapon per TS branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveRestoreCarry {
    pub dead_reset: bool,
    pub flashlight: bool,
}

/// `restoreCarry` decision: dead when `carry_health <= 0`.
pub fn live_restore_carry(carry_health: i32, carry_flags: i32) -> LiveRestoreCarry {
    LiveRestoreCarry {
        dead_reset: carry_health <= 0,
        flashlight: (carry_flags & 0x400000) != 0,
    }
}

/// `afterClientThink` plan (`afterClientThink` override).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveAfterThink {
    pub buttons_only: bool,
    pub run_super: bool,
    pub run_falling_damage: bool,
}

/// `afterClientThink` decision: N64 camera-hold buttons-only else super
/// plus falling damage while playing. Host sets `state.buttons` from
/// movement when `buttons_only`; the host calls
/// `crate::q2_rerelease_environment::q2_rerelease_falling_damage`
/// only when `run_falling_damage` holds.
pub fn live_after_think(
    intermission: bool,
    map_empty: bool,
    is_n64: bool,
    deathmatch: bool,
    camera_set: bool,
    playing: bool,
) -> LiveAfterThink {
    let buttons_only =
        intermission_buttons_only(intermission, map_empty, is_n64, deathmatch, camera_set);
    LiveAfterThink {
        buttons_only,
        run_super: !buttons_only,
        run_falling_damage: !buttons_only && playing,
    }
}

/// `RereleasePlayersLive::after_client_think` outcome: the
/// [`LiveAfterThink`] plan plus the falling-damage kernel result when
/// `run_falling_damage` holds. The host executes the plan's super leg,
/// then applies the falling outcome's sound/noise/damage legs via a
/// `Q2WorldEffectsHost`-like trait.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveAfterThinkWithFalling {
    pub plan: LiveAfterThink,
    pub falling: Option<RereleaseFallingOutcome>,
}

/// `beginFrame` plan (`beginFrame` override): awaiting pump vs super.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveBeginFrame {
    pub awaiting_pump: bool,
    pub run_super: bool,
}

/// `beginFrame` decision over [`awaiting_pump`] (500ms gate).
/// Awaiting always blocks the base frame; the pump runs `putInServer`.
pub fn live_begin_frame(awaiting_respawn: bool, now: f64, playing: bool) -> LiveBeginFrame {
    if !playing {
        return LiveBeginFrame {
            awaiting_pump: false,
            run_super: false,
        };
    }
    LiveBeginFrame {
        awaiting_pump: awaiting_respawn && awaiting_pump(now),
        run_super: !awaiting_respawn,
    }
}

/// `deadFrame` outcome (`deadFrame` override): coop route vs respawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveDeadFrame {
    pub kind: DeadFrame,
    pub clear_latched: bool,
}

/// `deadFrame` decision over [`dead_frame`]; respawn clears the latch.
pub fn live_dead_frame(
    now: f64,
    respawn_time: f64,
    coop_restart_time: f64,
    latched: i32,
    deathmatch: bool,
    force_respawn: bool,
    coop_gate: bool,
) -> LiveDeadFrame {
    let kind = dead_frame(
        now,
        respawn_time,
        coop_restart_time,
        latched,
        deathmatch,
        force_respawn,
        coop_gate,
    );
    LiveDeadFrame {
        kind,
        clear_latched: kind == DeadFrame::Respawn,
    }
}

/// `beginRereleaseIntermission` plan (`beginRereleaseIntermission`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveIntermission {
    pub already: bool,
    pub revive_dead: Vec<u32>,
    pub clear_coop_keys: bool,
    pub achievement: Option<String>,
    pub callbacks: Vec<ExtensionCallback>,
    pub exit: IntermissionExit,
    pub camera_index: usize,
    pub needs_camera: bool,
    pub move_to_camera: bool,
}

/// `beginRereleaseIntermission` decision. `dead_players` are the
/// connected dead actors the host revives (with the coop health fix
/// for instanced items); `achievement` is the worldspawn `achievement`
/// value when present (host emits it, end-of-unit maps only). Camera
/// slot uses [`intermission_camera_index`]; the host places the camera
/// body. `coop` gates the key clear (coop mode only).
pub fn live_begin_intermission(
    already_intermission: bool,
    map_end_of_unit: bool,
    flags: i32,
    deathmatch: bool,
    coop: bool,
    has_extension: bool,
    dead_players: Vec<u32>,
    achievement: Option<String>,
    authored_cameras: usize,
    random_4: usize,
    camera_already_set: bool,
) -> LiveIntermission {
    let (callbacks, exit) =
        intermission_extension_callbacks(map_end_of_unit, flags, deathmatch, has_extension);
    let camera_index = intermission_camera_index(authored_cameras, random_4);
    LiveIntermission {
        already: already_intermission,
        revive_dead: if already_intermission {
            Vec::new()
        } else {
            dead_players
        },
        clear_coop_keys: map_end_of_unit && coop,
        achievement: if already_intermission || !map_end_of_unit {
            None
        } else {
            achievement
        },
        callbacks,
        exit,
        camera_index,
        needs_camera: !already_intermission
            && !camera_already_set
            && exit == IntermissionExit::Stay,
        move_to_camera: !already_intermission && exit == IntermissionExit::Stay,
    }
}

/// `checkRules` plan (`checkRules` override).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveCheckRules {
    pub fade_until: Option<f64>,
    pub clear_fade_flag: bool,
    pub restart_level: bool,
    pub run_super: bool,
}

/// `checkRules` decision: intermission fade gate, then coop restart
/// (`restart-level` emit), else the base rules. When the fade flag is
/// set during an exit intermission the whole fade block returns, as TS.
pub fn live_check_rules(
    intermission: bool,
    exit: bool,
    map_empty: bool,
    flags: i32,
    fade_until: Option<f64>,
    now: f64,
    coop_restart_time: f64,
) -> LiveCheckRules {
    if intermission && map_empty {
        return LiveCheckRules {
            fade_until,
            clear_fade_flag: false,
            restart_level: false,
            run_super: false,
        };
    }
    if intermission && exit && (flags & INTERMISSION_FADE_FLAG) != 0 {
        let (next, cleared) = intermission_fade(flags, fade_until, now);
        return LiveCheckRules {
            fade_until: next,
            clear_fade_flag: cleared,
            restart_level: false,
            run_super: false,
        };
    }
    if coop_restart_time != 0.0 && now >= coop_restart_time {
        return LiveCheckRules {
            fade_until,
            clear_fade_flag: false,
            restart_level: true,
            run_super: false,
        };
    }
    LiveCheckRules {
        fade_until,
        clear_fade_flag: false,
        restart_level: false,
        run_super: true,
    }
}

/// `beforeExitLevel` plan (`beforeExitLevel` override).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveExitLevel {
    pub full_clear: bool,
    pub callbacks: Vec<ExtensionCallback>,
}

/// `beforeExitLevel` decision: flag 8 full clear + `leaveUnit` on `*`.
pub fn live_before_exit_level(
    map_end_of_unit: bool,
    flags: i32,
    has_extension: bool,
) -> LiveExitLevel {
    LiveExitLevel {
        full_clear: exit_level_clears(flags),
        callbacks: exit_level_extension_callbacks(map_end_of_unit, has_extension),
    }
}

/// `fadeFrame` plan (`fadeFrame`): screen-blend emit per connected
/// player while the fade window is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveFadeFrame {
    pub alpha: Option<f64>,
    pub emit_blend: bool,
    pub check_rules: bool,
}

/// `fadeFrame` decision over [`screen_blend`].
pub fn live_fade_frame(fade_until: Option<f64>, now: f64) -> LiveFadeFrame {
    match fade_until {
        None => LiveFadeFrame {
            alpha: None,
            emit_blend: false,
            check_rules: false,
        },
        Some(until) if now >= until => LiveFadeFrame {
            alpha: None,
            emit_blend: false,
            check_rules: true,
        },
        Some(until) => LiveFadeFrame {
            alpha: Some(screen_blend(until, now)),
            emit_blend: true,
            check_rules: false,
        },
    }
}

/// `moveToCamera` plan (`moveToCamera`): per-player reset set the host
/// applies at the camera origin/angles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveMoveCamera {
    pub respawn_dead: bool,
    pub clear_powerups: bool,
    pub reset_invisibility: bool,
    pub invulnerable_from_god: bool,
    pub hide_view: bool,
    pub freeze_movement: bool,
    pub show_scores_deathmatch: bool,
}

/// `moveToCamera` decision: entering respawns dead players; scores show
/// in deathmatch. Host clears powerups/weapons, zeroes view and hides.
pub fn live_move_camera(entering: bool, deathmatch: bool) -> LiveMoveCamera {
    LiveMoveCamera {
        respawn_dead: entering,
        clear_powerups: true,
        reset_invisibility: true,
        invulnerable_from_god: true,
        hide_view: true,
        freeze_movement: true,
        show_scores_deathmatch: deathmatch,
    }
}

/// `finishCamera` exit derivation (`finishCamera`).
pub fn live_finish_camera(playing: bool, map: &str) -> bool {
    finish_camera_exit(playing, map)
}

/// `emitFlashlight` gate (`emitFlashlight`).
pub fn live_flashlight(flashlight: bool, playing: bool, health: f64) -> bool {
    flashlight_enabled(flashlight, playing, health)
}

/// `clientCommand` help routing (`clientCommand` override).
pub fn live_help(command: &str, deathmatch: bool, has_extension: bool) -> bool {
    help_command(command, deathmatch, has_extension)
}

/// `putInServer` full plan (`putInServer` override).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePutInServer {
    pub kind: PutInServerOutcome,
    pub selected: Option<SelectedSpawnPlacement>,
    pub give_nuke: bool,
    pub callbacks: Vec<ExtensionCallback>,
}

/// `putInServer` decision over [`put_in_server`] + [`selected_spawn`] +
/// [`gives_nuke`]. Host holds the awaiting camera, applies the clip mask
/// and base placement, then `postRespawn` when it was waiting.
pub fn live_put_in_server(
    spot: bool,
    squad_spawn: bool,
    singleplayer: bool,
    awaiting: bool,
    coop: bool,
    collision_enabled: bool,
    spot_origin: [f64; 3],
    spot_angles: [f64; 3],
    deathmatch: bool,
    map_name: &str,
    use_q2_inventory: bool,
    has_extension: bool,
) -> LivePutInServer {
    live_put_in_server_placed(
        spot,
        squad_spawn,
        singleplayer,
        awaiting,
        coop,
        collision_enabled,
        spot_origin,
        spot_angles,
        deathmatch,
        map_name,
        use_q2_inventory,
        has_extension,
        [0.0, 0.0, 0.0],
        false,
    )
}

/// `putInServer` decision with a landmark landing: `placed_velocity` /
/// `from_landmark` are the `placeQ2Landmark` result the host composed
/// (`zero` / `false` when no landmark was placed). Over
/// [`put_in_server`] + [`selected_spawn_placed`] + [`gives_nuke`].
pub fn live_put_in_server_placed(
    spot: bool,
    squad_spawn: bool,
    singleplayer: bool,
    awaiting: bool,
    coop: bool,
    collision_enabled: bool,
    spot_origin: [f64; 3],
    spot_angles: [f64; 3],
    deathmatch: bool,
    map_name: &str,
    use_q2_inventory: bool,
    has_extension: bool,
    placed_velocity: [f64; 3],
    from_landmark: bool,
) -> LivePutInServer {
    let kind = put_in_server(
        spot,
        squad_spawn,
        singleplayer,
        awaiting,
        coop,
        collision_enabled,
    );
    let selected = match &kind {
        PutInServerOutcome::Proceed { .. } if !squad_spawn => Some(selected_spawn_placed(
            spot_origin,
            spot_angles,
            placed_velocity,
            from_landmark,
            deathmatch,
        )),
        _ => None,
    };
    let give_nuke = gives_nuke(map_name, deathmatch, use_q2_inventory);
    let callbacks = spawned_extension_callbacks(has_extension);
    LivePutInServer {
        kind,
        selected,
        give_nuke,
        callbacks,
    }
}

/// `respawn` plan (`respawn` override).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveRespawn {
    pub outcome: RespawnOutcome,
    pub copy_corpse: bool,
    pub clear_server_flag1: bool,
}

/// `respawn` decision: singleplayer emits `load-menu`.
pub fn live_respawn(singleplayer: bool, spectator: bool) -> LiveRespawn {
    let outcome = respawn_outcome(singleplayer);
    LiveRespawn {
        outcome,
        copy_corpse: outcome == RespawnOutcome::PutInServer && !spectator,
        clear_server_flag1: outcome == RespawnOutcome::PutInServer,
    }
}

/// `postRespawn` plan (`postRespawn`): teleport hold + event.
/// Host skips the hold while server flag 1 is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LivePostRespawn {
    pub apply_hold: bool,
}

/// `postRespawn` decision over [`post_respawn_hold`].
pub fn live_post_respawn(server_flag1: bool) -> LivePostRespawn {
    LivePostRespawn {
        apply_hold: post_respawn_hold(server_flag1),
    }
}

/// `coopRespawn` plan (`coopRespawn`): respawn vs spectate hold.
/// Host runs the `noclip`/chase spectate when spectating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveCoopRespawn {
    pub outcome: CoopRespawnOutcome,
    pub to_waiting: bool,
    pub to_no_lives: bool,
}

/// `coopRespawn` decision over [`coop_respawn_outcome`].
pub fn live_coop_respawn(
    coop_lives: bool,
    lives: i32,
    squad_respawn: bool,
    any_alive: bool,
    has_target: bool,
) -> LiveCoopRespawn {
    let outcome = coop_respawn_outcome(coop_lives, lives, squad_respawn, any_alive, has_target);
    LiveCoopRespawn {
        outcome,
        to_waiting: outcome == CoopRespawnOutcome::SpectateWaiting,
        to_no_lives: outcome == CoopRespawnOutcome::NoLives,
    }
}

/// Squad scan result (`squadTarget`): per-alive-player verdicts plus
/// the first `Ok` alive index (host stores each verdict as that
/// player's `coopRespawnState` and places the squad spawn).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSquadScan {
    pub verdicts: Vec<SquadVerdict>,
    pub target: Option<usize>,
}

/// `squadTarget` scan over [`squad_candidate`] in player order.
/// Dead players (`dead`) are skipped entirely, as TS `continue`s them.
pub fn live_squad_target(
    dead: &[bool],
    last_damage_until: &[f64],
    monsters_searching_self: &[bool],
    searching_global: bool,
    firing_until: &[f64],
    now: f64,
    grounded: &[bool],
    water_level: &[i32],
    spot_found: &[bool],
) -> LiveSquadScan {
    let mut verdicts = Vec::new();
    let mut target = None;
    let n = dead.len();
    for i in 0..n {
        if *dead.get(i).unwrap_or(&true) {
            continue;
        }
        let verdict = squad_candidate(
            *last_damage_until.get(i).unwrap_or(&0.0),
            *monsters_searching_self.get(i).unwrap_or(&false),
            searching_global,
            *firing_until.get(i).unwrap_or(&0.0),
            now,
            *grounded.get(i).unwrap_or(&false),
            *water_level.get(i).unwrap_or(&0),
            *spot_found.get(i).unwrap_or(&false),
        );
        if verdict == SquadVerdict::Ok && target.is_none() {
            target = Some(verdicts.len());
        }
        verdicts.push(verdict);
    }
    LiveSquadScan { verdicts, target }
}

/// `findRespawnSpot` yaw-probe inputs (host trace booleans). The host
/// traces with mask [`RESPAWN_MASK`] over the yaw sweep
/// [`RESPAWN_YAWS`]; the floor height gates are
/// [`respawn_floor_ok`] / [`respawn_height_ok`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RespawnProbe {
    pub start_clear: bool,
    pub up_clear: bool,
    pub back_clear: bool,
    pub floor_is_world: bool,
    pub floor_clear: bool,
    pub floor_has_contact: bool,
    pub low_ceiling_ok: bool,
    pub height_ok: bool,
    /// Height exceeds 18 units (`RESPAWN_HEIGHT_FAR`).
    pub height_far: bool,
    /// Both long-height point traces reach the floor (`fraction == 1`).
    pub far_traces_clear: bool,
}

/// `findRespawnSpot` per-yaw gate. Returns the first yaw index that
/// clears (host traces each probe with the TS offsets).
pub fn live_respawn_spot(probes: &[RespawnProbe]) -> Option<usize> {
    probes.iter().position(|p| {
        p.start_clear
            && p.up_clear
            && p.back_clear
            && p.floor_is_world
            && p.floor_clear
            && p.floor_has_contact
            && p.low_ceiling_ok
            && p.height_ok
            && (!p.height_far || p.far_traces_clear)
    })
}

/// `spawnPlacement` plan (`spawnPlacement` override).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSpawnPlacement {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub from_landmark: bool,
}

/// `spawnPlacement` decision: squad override else the stored selected
/// placement else the base spot (host computes the base leg).
pub fn live_spawn_placement(
    squad: Option<([f64; 3], [f64; 3])>,
    selected: Option<SelectedSpawnPlacement>,
    base: Option<([f64; 3], [f64; 3])>,
) -> Option<LiveSpawnPlacement> {
    if let Some((origin, angles)) = squad {
        return Some(LiveSpawnPlacement {
            origin,
            angles,
            velocity: [0.0, 0.0, 0.0],
            from_landmark: false,
        });
    }
    if let Some(picked) = selected {
        return Some(LiveSpawnPlacement {
            origin: picked.origin,
            angles: picked.angles,
            velocity: picked.velocity,
            from_landmark: picked.from_landmark,
        });
    }
    base.map(|(origin, angles)| LiveSpawnPlacement {
        origin,
        angles,
        velocity: [0.0, 0.0, 0.0],
        from_landmark: false,
    })
}

/// Kernel delegation names (`worldEffects` / `damageFeedback` /
/// `buildView` / `clientAnimation` / `killBox` / `obituary` overrides).
pub const WORLD_EFFECTS_KERNEL: &str = "q2RereleaseWorldEffects";
/// `damageFeedback` target kernel.
pub const DAMAGE_FEEDBACK_KERNEL: &str = "q2RereleaseDamageFeedback";
/// `buildView` target kernel.
pub const BUILD_VIEW_KERNEL: &str = "q2RereleaseBuildView";
/// `clientAnimation` target kernel.
pub const CLIENT_ANIMATION_KERNEL: &str = "q2RereleaseClientAnimation";
/// `killBox` target kernel.
pub const KILLBOX_KERNEL: &str = "killQ2RereleaseBox";
/// `obituary` target kernel.
pub const OBITUARY_KERNEL: &str = "q2RereleaseObituary";

/// `killBox` plan (`killBox` override): deadly + exact targets.
/// Host executes `killQ2RereleaseBox(entity, game, this, true, true)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveKillbox {
    pub deadly: bool,
    pub exact: bool,
}

/// `killBox` decision.
pub fn live_killbox() -> LiveKillbox {
    LiveKillbox {
        deadly: true,
        exact: true,
    }
}

/// `obituary` plan (`obituary` override): host runs
/// `q2RereleaseObituary` + `applyScore` + `localized-print` emit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveObituary {
    pub no_point_loss: bool,
}

/// `obituary` decision: `noPointLoss` from the q2 cause native edition.
pub fn live_obituary(no_point_loss: bool) -> LiveObituary {
    LiveObituary { no_point_loss }
}

/// `fallingDamage` override: rerelease falling damage is a no-op here;
/// water/fall handling lives in the environment kernel via
/// `afterClientThink` (see [`live_after_think`] and
/// [`PlayerMachine::apply_falling_damage`]).
pub fn live_falling_damage() -> bool {
    false
}

/// `fallingDamage` application leg (`q2RereleaseFallingDamage`).
/// Consumes the pmove impact stored on the machine, runs the
/// `q2_rerelease_environment` kernel, and updates the machine's
/// fall/bob/event bookkeeping. The host executes the returned
/// damage/sound/noise legs via a `Q2WorldEffectsHost`-like trait.
/// See [`RereleasePlayersLive::falling_damage`] for the director dispatch.
pub fn live_falling_damage_for(
    machine: &mut PlayerMachine,
    dead: bool,
    noclip: bool,
    spectator: bool,
    health: f64,
    water_level: i32,
    deathmatch: bool,
    deathmatch_no_fall_damage: bool,
    now: f64,
    frame_seconds: f64,
) -> RereleaseFallingOutcome {
    machine.apply_falling_damage(
        dead,
        noclip,
        spectator,
        health,
        water_level,
        deathmatch,
        deathmatch_no_fall_damage,
        now,
        frame_seconds,
    )
}

/// `worldEffects` plan: host delegates to
/// `crate::q2_rerelease_environment::q2_rerelease_world_effects`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveWorldEffects {
    pub delegate: bool,
}

/// `worldEffects` decision.
pub fn live_world_effects() -> LiveWorldEffects {
    LiveWorldEffects { delegate: true }
}

/// `worldEffects` application leg
/// (`q2RereleaseWorldEffects(context, extra)`). Runs the environment
/// kernel over the machine's [`RereleaseEffectsState`]. The host executes
/// the returned `RereleaseEnvEvent` list (sound/noise/damage) — sound,
/// noise, and environment damage need a `Q2WorldEffectsHost`-like trait
/// (entity `flags`, `game.sound`, `hooks.noise`, `environmentDamage`).
pub fn live_world_effects_for(
    machine: &mut PlayerMachine,
    inputs: &RereleaseEffectsInputs,
) -> Vec<RereleaseEnvEvent> {
    machine.apply_world_effects(inputs)
}

/// `buildView` blend (`buildView` override): fade-window override over
/// the view kernel (`crate::q2_rerelease_view::q2_rerelease_build_view`).
pub fn live_build_view_blend(fade_until: Option<f64>, now: f64) -> Option<f64> {
    build_view_blend(fade_until, now)
}

/// `damageFeedback` / `clientAnimation` delegation markers. The host
/// calls `crate::q2_rerelease_view::q2_rerelease_damage_feedback` and
/// `crate::q2_rerelease_view::q2_rerelease_client_animation` with the
/// machine `extra` state; the director provides the `bobSkip` gate the
/// view layer reads.
pub fn live_view_bob_skip(machine: &PlayerMachine) -> bool {
    machine.bob_skip
}

/// Checkpoint snapshot (`captureRerelease`/`restoreRerelease`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveCheckpoint {
    pub version: i32,
    pub options: RereleaseOptions,
    pub coop_restart_time: f64,
    pub deadly_kill_box: bool,
    pub intermission_flags: i32,
    pub intermission_fade_until: Option<f64>,
    pub intermission_camera: Option<([f64; 3], [f64; 3])>,
    pub intermission_camera_set: bool,
    pub players: Vec<(u32, PlayerMachine)>,
    pub squad_spawns: Vec<(u32, ([f64; 3], [f64; 3]))>,
}

/// Director (`Q2RereleasePlayers` orchestration): module state plus
/// per-player [`PlayerMachine`] table. Host performs entity, inventory
/// and hook writes; methods return the plans above.
#[derive(Clone, Debug)]
pub struct RereleasePlayersLive {
    pub options: RereleaseOptions,
    pub machines: HashMap<u32, PlayerMachine>,
    pub coop_restart_time: f64,
    pub deadly_kill_box: bool,
    pub intermission_flags: i32,
    pub intermission_fade_until: Option<f64>,
    pub intermission_camera: Option<([f64; 3], [f64; 3])>,
    pub intermission_camera_set: bool,
    pub intermission: IntermissionKind,
    pub extension: bool,
    pub squad_spawns: HashMap<u32, ([f64; 3], [f64; 3])>,
    pub selected_spawns: HashMap<u32, SelectedSpawnPlacement>,
}

impl Default for RereleasePlayersLive {
    fn default() -> Self {
        RereleasePlayersLive {
            options: rerelease_options_default(),
            machines: HashMap::new(),
            coop_restart_time: 0.0,
            deadly_kill_box: false,
            intermission_flags: 0,
            intermission_fade_until: None,
            intermission_camera: None,
            intermission_camera_set: false,
            intermission: IntermissionKind::Playing,
            extension: false,
            squad_spawns: HashMap::new(),
            selected_spawns: HashMap::new(),
        }
    }
}

impl RereleasePlayersLive {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn machine(&self, actor: u32) -> Option<&PlayerMachine> {
        self.machines.get(&actor)
    }

    pub fn machine_mut(&mut self, actor: u32) -> Option<&mut PlayerMachine> {
        self.machines.get_mut(&actor)
    }

    /// `extra` admission check (`extra` throws when unadmitted).
    pub fn extra(&self, actor: u32) -> Result<&PlayerMachine, String> {
        self.machines
            .get(&actor)
            .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())
    }

    /// `attach`: create the machine, apply entry lives, return the plan.
    pub fn attach(
        &mut self,
        actor: u32,
        coop: bool,
        coop_lives: bool,
        coop_num_lives: i32,
    ) -> Result<LiveAdmission, String> {
        if self.machines.contains_key(&actor) {
            return Err("Q2 rerelease player is already admitted".to_string());
        }
        let mut machine = PlayerMachine::default();
        machine.enter(coop, coop_lives, coop_num_lives);
        let plan = live_attach(
            coop,
            coop_lives,
            coop_num_lives,
            self.extension,
            machine.auto_shield,
        );
        machine.lives = plan.lives;
        self.machines.insert(actor, machine);
        Ok(plan)
    }

    /// `userinfoChanged`: parse into the machine, return the plan.
    pub fn userinfo_changed(
        &mut self,
        actor: u32,
        source: &str,
        mode_deathmatch: bool,
        slot: i32,
        server_flagged: bool,
    ) -> Result<LiveUserinfo, String> {
        let plan = live_userinfo(source, mode_deathmatch, slot, server_flagged);
        let machine = self
            .machines
            .get_mut(&actor)
            .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())?;
        machine.bob_skip = plan.bob_skip;
        machine.auto_switch = plan.auto_switch;
        machine.auto_shield = plan.auto_shield;
        machine.dogtag = plan.dogtag.clone();
        Ok(plan)
    }

    /// `beginRereleaseIntermission` + `moveToCamera` recording.
    pub fn begin_intermission(
        &mut self,
        host: &dyn RereleasePlayersHost,
        map: &str,
        flags: i32,
        dead_players: Vec<u32>,
        achievement: Option<String>,
        authored_cameras: usize,
        random_4: usize,
    ) -> LiveIntermission {
        let already = !matches!(self.intermission, IntermissionKind::Playing);
        let plan = live_begin_intermission(
            already,
            end_of_unit(map),
            flags,
            host.mode() == "deathmatch",
            host.mode() == "coop",
            self.extension,
            dead_players,
            achievement,
            authored_cameras,
            random_4,
            self.intermission_camera_set,
        );
        if !already {
            self.intermission_flags = flags;
            self.intermission_fade_until = None;
            self.intermission = IntermissionKind::Intermission {
                map: map.to_string(),
                started: host.now(),
                exit: plan.exit == IntermissionExit::Exit,
            };
        }
        plan
    }

    /// `checkRules` with module state (fade + coop restart).
    pub fn check_rules(&mut self, host: &dyn RereleasePlayersHost) -> LiveCheckRules {
        let (intermission, exit, map_empty) = match &self.intermission {
            IntermissionKind::Playing => (false, false, false),
            IntermissionKind::Intermission { map, exit, .. } => (true, *exit, map.is_empty()),
        };
        let plan = live_check_rules(
            intermission,
            exit,
            map_empty,
            self.intermission_flags,
            self.intermission_fade_until,
            host.now(),
            self.coop_restart_time,
        );
        self.intermission_fade_until = plan.fade_until;
        if plan.clear_fade_flag {
            self.intermission_flags &= !INTERMISSION_FADE_FLAG;
        }
        if plan.restart_level {
            self.coop_restart_time = 0.0;
        }
        plan
    }

    /// `captureRerelease` snapshot.
    pub fn capture(&self) -> LiveCheckpoint {
        let mut players: Vec<(u32, PlayerMachine)> =
            self.machines.iter().map(|(k, v)| (*k, v.clone())).collect();
        players.sort_by_key(|(k, _)| *k);
        let mut squad_spawns: Vec<(u32, ([f64; 3], [f64; 3]))> =
            self.squad_spawns.iter().map(|(k, v)| (*k, *v)).collect();
        squad_spawns.sort_by_key(|(k, _)| *k);
        LiveCheckpoint {
            version: 1,
            options: self.options,
            coop_restart_time: self.coop_restart_time,
            deadly_kill_box: self.deadly_kill_box,
            intermission_flags: self.intermission_flags,
            intermission_fade_until: self.intermission_fade_until,
            intermission_camera: self.intermission_camera,
            intermission_camera_set: self.intermission_camera_set,
            players,
            squad_spawns,
        }
    }

    /// `restoreRerelease` snapshot restore.
    pub fn restore(&mut self, checkpoint: &LiveCheckpoint) {
        self.machines.clear();
        self.squad_spawns.clear();
        self.options = checkpoint.options;
        self.coop_restart_time = checkpoint.coop_restart_time;
        self.deadly_kill_box = checkpoint.deadly_kill_box;
        self.intermission_flags = checkpoint.intermission_flags;
        self.intermission_fade_until = checkpoint.intermission_fade_until;
        self.intermission_camera = checkpoint.intermission_camera;
        self.intermission_camera_set = checkpoint.intermission_camera_set;
        for (actor, machine) in &checkpoint.players {
            self.machines.insert(*actor, machine.clone());
        }
        for (actor, placement) in &checkpoint.squad_spawns {
            self.squad_spawns.insert(*actor, *placement);
        }
    }

    /// `movementImpact` dispatch (`players.ts` host leg).
    /// Called by the movement provider before `afterClientThink`.
    pub fn movement_impact(
        &mut self,
        actor: u32,
        impact_delta: f64,
        on_ladder: bool,
    ) -> Result<(), String> {
        let machine = self
            .machines
            .get_mut(&actor)
            .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())?;
        machine.movement_impact(impact_delta, on_ladder);
        Ok(())
    }

    /// `worldEffects` dispatch (`Q2RereleasePlayers.worldEffects`
    /// -> `q2RereleaseWorldEffects(context, extra)`). Host supplies
    /// water/powerup/health/time inputs; the returned `RereleaseEnvEvent`
    /// list is executed by the host (sound/noise/damage needs a
    /// `Q2WorldEffectsHost`-like trait — see notes on
    /// [`PlayerMachine::apply_world_effects`]).
    pub fn world_effects(
        &mut self,
        actor: u32,
        inputs: &RereleaseEffectsInputs,
    ) -> Result<Vec<RereleaseEnvEvent>, String> {
        let machine = self
            .machines
            .get_mut(&actor)
            .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())?;
        Ok(machine.apply_world_effects(inputs))
    }

    /// `fallingDamage` dispatch for the base `endFrame` path. Rerelease
    /// overrides this to a no-op (see [`live_falling_damage`]); falling
    /// damage runs via `afterClientThink`. This helper exposes the same
    /// kernel when a host wants to drive it directly.
    pub fn falling_damage(
        &mut self,
        actor: u32,
        dead: bool,
        noclip: bool,
        spectator: bool,
        health: f64,
        water_level: i32,
        deathmatch: bool,
        deathmatch_no_fall_damage: bool,
        now: f64,
        frame_seconds: f64,
    ) -> Result<RereleaseFallingOutcome, String> {
        let machine = self
            .machines
            .get_mut(&actor)
            .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())?;
        Ok(machine.apply_falling_damage(
            dead,
            noclip,
            spectator,
            health,
            water_level,
            deathmatch,
            deathmatch_no_fall_damage,
            now,
            frame_seconds,
        ))
    }

    /// `afterClientThink` full dispatch
    /// (`Q2RereleasePlayers.afterClientThink`). When
    /// [`live_after_think`] says `buttons_only` the host sets
    /// `state.buttons` from movement and skips the super call. Otherwise
    /// the host runs the super (`latch`/`weapon`/`chase`) and, when
    /// playing, [`PlayerMachine::apply_falling_damage`] consumes the
    /// `movementImpact` pair. Returns the plan plus the falling outcome
    /// (if any) so the host can emit sounds/noise/damage.
    pub fn after_client_think(
        &mut self,
        actor: u32,
        host: &dyn RereleasePlayersHost,
        dead: bool,
        noclip: bool,
        spectator: bool,
        health: f64,
        water_level: i32,
        frame_seconds: f64,
    ) -> Result<LiveAfterThinkWithFalling, String> {
        let intermission = !matches!(self.intermission, IntermissionKind::Playing);
        let map_empty = match &self.intermission {
            IntermissionKind::Playing => false,
            IntermissionKind::Intermission { map, .. } => map.is_empty(),
        };
        let is_n64 = host.is_n64();
        let deathmatch = host.mode() == "deathmatch";
        let camera_set = self.intermission_camera_set;
        let playing = matches!(self.intermission, IntermissionKind::Playing);
        let plan = live_after_think(
            intermission,
            map_empty,
            is_n64,
            deathmatch,
            camera_set,
            playing,
        );
        let falling = if plan.run_falling_damage {
            let machine = self
                .machines
                .get_mut(&actor)
                .ok_or_else(|| "Q2 rerelease player is not admitted".to_string())?;
            Some(machine.apply_falling_damage(
                dead,
                noclip,
                spectator,
                health,
                water_level,
                deathmatch,
                self.options.deathmatch_no_fall_damage,
                host.now(),
                frame_seconds,
            ))
        } else {
            // Even when falling is gated off, the TS kernel consumes
            // `impactDelta` only inside `q2RereleaseFallingDamage`;
            // when `afterClientThink` early-returns the impact is NOT
            // consumed. Preserve that: do nothing here.
            None
        };
        Ok(LiveAfterThinkWithFalling { plan, falling })
    }
}
