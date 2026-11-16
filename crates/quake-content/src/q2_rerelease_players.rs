// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease player kernels. Pure core of
//! `src/content/q2/rerelease/players.ts`: userinfo parsing, coop lives,
//! cloak alpha, and respawn timing.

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

/// Cloak alpha: 0 past the fade, else 0.1..1 over 2s.
pub fn cloak_alpha(invisibility_until: f64, fade_until: f64, now: f64) -> Option<f64> {
    if invisibility_until <= now {
        None
    } else if fade_until <= now {
        Some(0.0)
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
    let want = if spectator { spectator_password } else { password };
    let got = if spectator { stored_spectator } else { stored_password };
    if (spectator || !is_bot) && !want.is_empty() && want != PASSWORD_NONE && got != Some(want) {
        return Some(if spectator { CONNECT_SPECTATOR_PASSWORD } else { CONNECT_PASSWORD }.to_string());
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
pub fn dead_frame(now: f64, respawn_time: f64, coop_restart_time: f64, latched: i32, deathmatch: bool, force_respawn: bool, coop_gate: bool) -> DeadFrame {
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
pub fn intermission_buttons_only(intermission: bool, map_empty: bool, is_n64: bool, deathmatch: bool, camera_set: bool) -> bool {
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
pub fn frame_alpha(playing: bool, health: f64, invisibility_until: f64, fade_until: f64, now: f64) -> f64 {
    if playing && health > 0.0 && invisibility_until > now {
        ((fade_until - now) / INVIS_FADE_DIVISOR).clamp(0.1, 1.0)
    } else {
        1.0
    }
}

/// Player collision clip bit.
pub const COLLISION_BIT: i32 = 0x40000000;
/// Coop player-collision claim gate (`endFrame`).
pub fn coop_collision_claim(clip_mask: i32, can_take_damage: bool, coop: bool, collision_enabled: bool) -> bool {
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
pub fn coop_respawn_gate(coop_lives: bool, lives: i32, squad_respawn: bool, any_alive: bool, has_target: bool) -> CoopGate {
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
    if last_damage_until >= now || monsters_searching_self || (searching_global && firing_until >= now) {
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
pub fn coop_all_dead(healths: &[f64], lives: &[i32], deadly_kill_box: bool, coop_lives: bool) -> bool {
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
    if has_extension { vec![ExtensionCallback::Admitted] } else { Vec::new() }
}

/// Callbacks fired by `endFrame` in order (`beginPlayerFrame`,
/// super call, `endPlayerFrame`).
pub fn end_frame_extension_callbacks(has_extension: bool) -> Vec<ExtensionCallback> {
    if has_extension {
        vec![ExtensionCallback::BeginPlayerFrame, ExtensionCallback::EndPlayerFrame]
    } else {
        Vec::new()
    }
}

/// Callbacks fired by `putInServer` and the dead-restore path
/// (`extension.spawned`).
pub fn spawned_extension_callbacks(has_extension: bool) -> Vec<ExtensionCallback> {
    if has_extension { vec![ExtensionCallback::Spawned] } else { Vec::new() }
}

/// Intermission entry callbacks: `beforeLevelChange` always fires (when
/// an extension exists); `endOfUnit` fires for a `*` map unless flag 16
/// is set, or exits outright with flag 64 outside deathmatch (see
/// [`intermission_exit`]).
pub fn intermission_extension_callbacks(map_end_of_unit: bool, flags: i32, deathmatch: bool, has_extension: bool) -> (Vec<ExtensionCallback>, IntermissionExit) {
    let mut callbacks = if has_extension { vec![ExtensionCallback::BeforeLevelChange] } else { Vec::new() };
    if map_end_of_unit && (flags & INTERMISSION_SKIP_END) == 0 && has_extension {
        callbacks.push(ExtensionCallback::EndOfUnit);
    }
    let exit = intermission_exit(map_end_of_unit, flags, deathmatch);
    (callbacks, exit)
}

/// Callbacks fired by `beforeExitLevel`: `leaveUnit` on `*` maps.
pub fn exit_level_extension_callbacks(map_end_of_unit: bool, has_extension: bool) -> Vec<ExtensionCallback> {
    if map_end_of_unit && has_extension { vec![ExtensionCallback::LeaveUnit] } else { Vec::new() }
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
        alpha: frame_alpha(inputs.playing, inputs.health, inputs.invisibility_until, inputs.fade_until, inputs.now),
        flashlight_enabled: flashlight_enabled(inputs.flashlight, inputs.playing, inputs.health),
        claim_collision: inputs.playing
            && coop_collision_claim(inputs.clip_mask, inputs.can_take_damage, inputs.coop, inputs.collision_enabled)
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
        return PutInServerOutcome::WaitingSpawn { set_timeout: !awaiting };
    }
    PutInServerOutcome::Proceed {
        clip_mask: clip_mask(coop, collision_enabled),
        was_waiting: awaiting,
    }
}

/// Selected-spawn placement (`putInServer`): origin z nudge
/// ([`spawn_z_offset`]) with the pitch-third angles rule.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedSpawnPlacement {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// Port of the `selectedSpawns.set` placement shape.
pub fn selected_spawn(origin: [f64; 3], angles: [f64; 3], deathmatch: bool) -> SelectedSpawnPlacement {
    SelectedSpawnPlacement {
        origin: [origin[0], origin[1], origin[2] + spawn_z_offset(deathmatch)],
        angles: [angles[0] / 3.0, angles[1], angles[2]],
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

/// `recordDeath` outcome: the respawn/restart deadlines and the coop
/// lives decrement (when coop-lives counts). Debug printing of the
/// lives-out event is host-owned.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDeathOutcome {
    pub lives: i32,
    pub coop_lose_print: bool,
    /// Set when a survivor exists after the decrement.
    pub respawn_time: Option<f64>,
    /// Set when every player is dead.
    pub coop_restart_time: Option<f64>,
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
    };
    if deathmatch && force_respawn_time != 0.0 {
        outcome.respawn_time = Some(now + force_respawn_time);
    }
    if coop && coop_lives && outcome.lives != 0 {
        outcome.lives -= 1;
    }
    if coop {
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

#[cfg(test)]
mod q2_rerelease_players_tests {
    use super::*;

    #[test]
    fn userinfo() {
        assert_eq!(USERINFO_CAP, 2047);
        assert_eq!(name_slice(""), "badinfo");
        assert_eq!(name_slice(&"x".repeat(50)).len(), 31);
        assert_eq!(fov(0), 1);
        assert_eq!(fov(90), 90);
        assert_eq!(fov(200), 160);
        assert_eq!(hand(1), "left");
        assert_eq!(hand(2), "center");
        assert_eq!(hand(0), "right");
        assert_eq!(hand(9), "center");
        assert_eq!(autoswitch(2), 2);
        assert_eq!(autoswitch(0), 0);
        assert_eq!(display_name("bob", 3, true), "bob");
        assert_eq!(display_name("bob", 3, false), "##P3");
    }

    #[test]
    fn lives_and_alpha() {
        assert_eq!(initial_lives(3), 4);
        assert_eq!(cloak_alpha(0.0, 0.0, 5.0), None);
        assert_eq!(cloak_alpha(10.0, 4.0, 5.0), Some(0.0));
        assert_eq!(cloak_alpha(10.0, 6.0, 5.0), Some(0.5));
        assert_eq!(screen_blend(10.0, 5.0), 0.0);
        assert!((bob_move(1.6, 300.0) - 4.0).abs() < 1e-9);
        assert!((bob_move(0.8, 150.0) - 1.0).abs() < 1e-9);
        assert!((bob_move(1.6, 50.0) - 1.0).abs() < 1e-9);
        assert_eq!(carry_flags(-1), CARRY_FLAGS);
        assert_eq!(carry_flags(0), 0);
        assert!(nuke_gib(47, -100));
        assert!(!nuke_gib(47, -80));
        assert!(!nuke_gib(21, -100));
        assert_eq!(TRACKER_HEALTH, -100);
        assert_eq!(coop_restart_time(10.0), 15.0);
        assert_eq!(coop_respawn_time(10.0), 13.0);
    }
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
            self.bob_move =
                frame_seconds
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
        now: f64,
    ) -> FrameOutcome {
        if let Some(fade) = invis_fade_on_fire(self.last_firing_until, now) {
            self.invisibility_fade_until = fade;
        }
        FrameOutcome {
            alpha: frame_alpha(playing, health, self.invisibility_until, self.invisibility_fade_until, now),
            flashlight_enabled: flashlight_enabled(flashlight, playing, health),
            claim_collision:
                playing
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

    /// `death` tracker leg: tracker means rewrite to health -100
    /// with bonus damage (host applies the writes).
    pub fn tracker_death(&self, means: i32) -> bool {
        death_tracker(means)
    }
}
