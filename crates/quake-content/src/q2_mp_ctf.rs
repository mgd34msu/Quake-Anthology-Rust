// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 multiplayer CTF tables. Pure core of
//! `src/content/q2/multiplayer/ctf/types.ts`, `lmctf/types.ts`.

/// CTF flag entry: (team, classname, item, model, icon, effect).
pub const CTF_FLAGS: [(i32, &str, &str, &str, &str, i32); 2] = [
    (
        1,
        "item_flag_team1",
        "q2:item_flag_team1",
        "players/male/flag1.md2",
        "i_ctf1",
        0x40000,
    ),
    (
        2,
        "item_flag_team2",
        "q2:item_flag_team2",
        "players/male/flag2.md2",
        "i_ctf2",
        0x80000,
    ),
];
/// LMCTF runes: (kind, bit, classname, item, model, icon, name).
pub const LMCTF_RUNES: [(&str, i32, &str, &str, &str, &str, &str); 5] = [
    (
        "damage",
        1,
        "damage_rune",
        "q2:damage_rune",
        "models/ctf/damage/tris.md2",
        "a_strength",
        "Damage Artifact",
    ),
    (
        "haste",
        4,
        "haste_rune",
        "q2:haste_rune",
        "models/ctf/haste/tris.md2",
        "a_haste",
        "Haste Artifact",
    ),
    (
        "resist",
        2,
        "resist_rune",
        "q2:resist_rune",
        "models/ctf/resist/tris.md2",
        "a_resist",
        "Resist Artifact",
    ),
    (
        "regen",
        8,
        "regen_rune",
        "q2:regen_rune",
        "models/ctf/regen/tris.md2",
        "a_regen",
        "Regen Artifact",
    ),
    (
        "vampire",
        16,
        "vampire_rune",
        "q2:vampire_rune",
        "models/ctf/resist/tris.md2",
        "k_redkey",
        "Vampire Artifact",
    ),
];
/// LMCTF default rune mask.
pub const LMCTF_DEFAULT_RUNES: i32 = 15;
/// Other CTF team.
pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}
/// CTF team name.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}
/// Carried flag by inventory counts.
pub fn carried_flag(team1: usize, team2: usize) -> Option<i32> {
    if team1 > 0 {
        Some(1)
    } else if team2 > 0 {
        Some(2)
    } else {
        None
    }
}
/// Rune by kind.
pub fn rune_by_kind(
    kind: &str,
) -> Option<(
    &'static str,
    i32,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    LMCTF_RUNES.iter().find(|rune| rune.0 == kind).copied()
}
/// Rune bit mask of a kind set.
pub fn rune_mask(kinds: &[&str]) -> i32 {
    kinds
        .iter()
        .filter_map(|kind| rune_by_kind(kind).map(|rune| rune.1))
        .sum()
}

// ---------------------------------------------------------------------------
// Live multiplayer rules dispatch. `Q2CtfFlags` in
// `src/content/q2/multiplayer/ctf/flags.ts` (spawn/touch/reset/drop)
// and `LmctfRunes` in `src/content/q2/multiplayer/lmctf/runes.ts`
// (spawn/touch/drop) over the `CTF_FLAGS` / `LMCTF_RUNES` tables above.
// Match scores and inventory writes stay host-owned; routing, gating
// and spawn parameters here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Flag team by classname (`ctfFlagTeam`).
pub fn flag_team_for(classname: &str) -> Option<i32> {
    if classname == CTF_FLAGS[0].1 {
        Some(1)
    } else if classname == CTF_FLAGS[1].1 {
        Some(2)
    } else {
        None
    }
}

/// Flag spawn parameters (`Q2CtfFlags::spawn`: team model, team effect,
/// render 512, frame 173; setup two frames later, animate every 0.1s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlagSpawn {
    pub team: i32,
    pub model: &'static str,
    pub effect: i32,
    pub render: i32,
    pub frame: i32,
    pub setup_delay_frames: i32,
    pub animate_period: f64,
}

/// Flag spawn parameters for a flag classname.
pub fn flag_spawn(classname: &str) -> Option<FlagSpawn> {
    let team = flag_team_for(classname)?;
    let row = CTF_FLAGS.iter().find(|entry| entry.0 == team)?;
    Some(FlagSpawn {
        team,
        model: row.3,
        effect: row.5,
        render: 512,
        frame: 173,
        setup_delay_frames: 2,
        animate_period: 0.1,
    })
}

/// Flag location state (`Q2CtfFlags::state`): a dropped body wins over
/// the base check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagState {
    Base,
    Dropped,
    Taken,
}

/// Flag state from host-observable inputs.
pub fn flag_state(has_dropped: bool, solid_trigger: bool) -> FlagState {
    if has_dropped {
        FlagState::Dropped
    } else if solid_trigger {
        FlagState::Base
    } else {
        FlagState::Taken
    }
}

/// CTF scoring (`pickup` branches): return +1, capture +15.
pub const FLAG_RETURN_SCORE: i32 = 1;
/// CTF scoring: capture.
pub const FLAG_CAPTURE_SCORE: i32 = 15;
/// CTF assist: teammate returned the flag within ten seconds.
pub const FLAG_ASSIST_RETURN_SCORE: i32 = 1;
/// CTF assist: teammate fragged the carrier within ten seconds.
pub const FLAG_ASSIST_FRAG_SCORE: i32 = 2;
/// CTF assist: teammate score on a capture.
pub const FLAG_TEAMMATE_ASSIST_SCORE: i32 = 10;
/// Assist window (ten seconds after a return/frag).
pub const FLAG_ASSIST_WINDOW: f64 = 10.0;
/// Dropped-flag owner grace (`dropTouch`: owner ignored for 2s).
pub const FLAG_DROP_GRACE: f64 = 2.0;
/// Spawnflags bit marking a dropped flag (`drop` sets 0x10000; the
/// dropped check masks 0x30000).
pub const FLAG_DROPPED_SPAWNFLAGS: i32 = 0x10000;
/// Spawnflags bit firing map targets after a pickup (`targets`).
pub const FLAG_TARGET_SPAWNFLAGS: i32 = 0x40000;

/// Flag touch dispatch (`Q2CtfFlags::pickup` branch order): own-team
/// touches return a dropped flag or capture, enemy touches pick up,
/// and repeat touches are ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagTouchOutcome {
    Ignore,
    Return,
    Capture,
    Targets,
    Pickup,
}

/// Route a flag touch. `phase_gated` covers setup/pregame, `dropped`
/// marks a loose flag body, and `carrying` carries the enemy flag item.
pub fn flag_touch(
    flag_team: i32,
    player_team: i32,
    dropped: bool,
    carrying: bool,
    solid_trigger: bool,
    phase_gated: bool,
    spectator: bool,
) -> FlagTouchOutcome {
    if phase_gated || player_team == 0 || spectator {
        return FlagTouchOutcome::Ignore;
    }
    if !solid_trigger {
        return FlagTouchOutcome::Ignore;
    }
    if player_team == flag_team {
        if dropped {
            FlagTouchOutcome::Return
        } else if !carrying {
            FlagTouchOutcome::Targets
        } else {
            FlagTouchOutcome::Capture
        }
    } else if carrying {
        FlagTouchOutcome::Ignore
    } else {
        FlagTouchOutcome::Pickup
    }
}

/// Dropped-flag touch gate (`CTFDropFlagTouch`): the drop owner cannot
/// re-touch inside the grace window.
pub fn flag_drop_touch_allowed(is_owner: bool, now: f64, timestamp: f64) -> bool {
    !(is_owner && now < timestamp + FLAG_DROP_GRACE)
}

/// Every flag classname the CTF item module registers.
pub fn flag_classnames() -> Vec<&'static str> {
    CTF_FLAGS.iter().map(|entry| entry.1).collect()
}

/// `register` guard: duplicates and unknown classnames fail closed.
pub fn register_flag(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 CTF flag already registered: {}", classname));
    }
    if flag_team_for(classname).is_none() {
        return Err(format!("Q2 CTF flag is not registered: {}", classname));
    }
    Ok(())
}

/// LMCTF rune spawn row (`LmctfRunes::spawn`: count = bit, vampire adds
/// effect 0x400 and render 1024; `toss` sets spawnflags 0x10000).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuneSpawn {
    pub kind: &'static str,
    pub bit: i32,
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub count: i32,
    pub effects: i32,
    pub render: i32,
    pub spawnflags: i32,
}

/// Rune spawn row for a rune classname, None for unknown classnames.
pub fn rune_spawn(classname: &str) -> Option<RuneSpawn> {
    LMCTF_RUNES
        .iter()
        .find(|entry| entry.2 == classname)
        .map(|entry| RuneSpawn {
            kind: entry.0,
            bit: entry.1,
            classname: entry.2,
            item: entry.3,
            model: entry.4,
            icon: entry.5,
            name: entry.6,
            count: entry.1,
            effects: if entry.0 == "vampire" { 0x400 } else { 0 },
            render: if entry.0 == "vampire" { 1024 } else { 0 },
            spawnflags: FLAG_DROPPED_SPAWNFLAGS,
        })
}

/// Damage multiplier while the damage rune is held (`damage`: 1.75x,
/// truncated); every other held kind passes damage through.
pub const RUNE_DAMAGE_MULTIPLIER: f64 = 1.75;

/// Rune damage dispatch (`LmctfRunes::damage`).
pub fn rune_damage(held_kind: Option<&str>, amount: f64) -> f64 {
    if held_kind == Some("damage") {
        (amount * RUNE_DAMAGE_MULTIPLIER) as i32 as f64
    } else {
        amount
    }
}

/// Rune touch gate: base touches (`lmctf:Rune_Touch`) are ungated,
/// dropped touches (`lmctf:Rune_DropTouch`) refuse their drop owner.
pub fn rune_touch_allowed(is_dropped: bool, is_owner: bool) -> bool {
    if is_dropped {
        !is_owner
    } else {
        true
    }
}

/// Every LMCTF rune classname.
pub fn rune_classnames() -> Vec<&'static str> {
    LMCTF_RUNES.iter().map(|entry| entry.2).collect()
}

/// Rune `register` guard: duplicates and unknown classnames fail closed.
pub fn register_rune(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 LMCTF rune already registered: {}", classname));
    }
    if rune_spawn(classname).is_none() {
        return Err(format!("Q2 LMCTF rune is not registered: {}", classname));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live host seam (`Q2GameServices` + `Q2CtfHooks`/`LmctfHooks` substitute).
// The live classes below (`Q2CtfFlags`/`Q2CtfTechs`/`Q2Ctf`,
// `LmctfFlags`/`LmctfRunes`/`LmctfVote`/`LmctfWeapons`/`Q2Lmctf`) drive this
// trait; the orchestrator implements it over the shared registries, body
// tables, combat authority and movement providers. `Q2Foundation` already
// covers create/remove/schedule/cancel/targets; inventory, combat,
// print/emit, damage and end-level are the remaining host-owned effects.
// ---------------------------------------------------------------------------

/// Small vector kernels (`fields.ts` add/subtract/scale/dot/length).
pub fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
pub fn vnorm(a: [f64; 3]) -> [f64; 3] {
    let len = vlen(a);
    if len == 0.0 { [0.0, 0.0, 0.0] } else { vscale(a, 1.0 / len) }
}
pub fn vmid(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    vscale(vadd(a, b), 0.5)
}

/// Entity snapshot read through the host seam (`Q2Entity` fields the CTF /
/// LMCTF live layer reads; writes go through the `set_*` methods).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2MpEntity {
    pub classname: String,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub solid: String,
    pub motion: String,
    pub visible: bool,
    pub frame: i32,
    pub model: String,
    pub model3: String,
    pub effects: i32,
    pub render_flags: i32,
    pub server_flags: i32,
    pub spawnflags: i32,
    pub owner: Option<quake_contracts::identity::ActorId>,
    pub timestamp: f64,
    pub count: i32,
    pub target: String,
    pub targetname: String,
    pub damage: f64,
    pub clip_mask: i32,
    pub sound: String,
    pub max_health: f64,
    pub view_height: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub enemy: Option<quake_contracts::identity::ActorId>,
}

/// Trace result (`Q2GameServices::host.trace`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2MpTrace {
    pub end: [f64; 3],
    pub fraction: f64,
    pub start_solid: bool,
    pub all_solid: bool,
    pub hit_actor: Option<quake_contracts::identity::ActorId>,
    pub hit_player: bool,
}

/// Scoreboard row (`Q2CtfScoreRow` / `LmctfScoreRow` shared shape).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MpScoreRow {
    pub slot: i32,
    pub name: String,
    pub score: i32,
    pub ping: i32,
    pub carried: Option<i32>,
}

/// CTF HUD view (`Q2CtfEvent` hud).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtfHudView {
    pub team: i32,
    pub captures: [i32; 2],
    pub flag_states: [String; 2],
    pub carried: Option<i32>,
    pub tech: Option<String>,
    pub id_target: Option<quake_contracts::identity::ActorId>,
    pub blink_team: Option<i32>,
    pub status: String,
}

/// CTF scoreboard view (`Q2CtfEvent` scoreboard).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtfScoreboardView {
    pub red: Vec<MpScoreRow>,
    pub blue: Vec<MpScoreRow>,
    pub spectators: Vec<MpScoreRow>,
    pub captures: [i32; 2],
    pub totals: [i32; 2],
    pub layout: String,
}

/// Admin settings (`Q2CtfAdminSettings`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtfAdminSettings {
    pub match_minutes: i32,
    pub setup_minutes: i32,
    pub start_seconds: i32,
    pub weapons_stay: bool,
    pub instant_items: bool,
    pub quad_drop: bool,
    pub instant_weapons: bool,
    pub match_lock: bool,
}

/// Live host seam for the Q2 multiplayer CTF/LMCTF layers. The orchestrator
/// implements this over `Q2Foundation` (`Q2Host` clock/schedule/registry),
/// the item/inventory authority, the combat authority and the presentation
/// emit path. Methods mirror the TS `Q2GameServices` / `Q2CtfHooks` /
/// `LmctfHooks` surface the live classes call.
pub trait Q2MpHost {
    /// Frame clock.
    fn now(&self) -> f64;
    /// Deterministic random draw (`host.random()`).
    fn random(&mut self) -> f64;
    /// Frame step (`host.frameSeconds()`).
    fn frame_seconds(&self) -> f64 {
        crate::q2_foundation::Q2_FRAME_SECONDS
    }
    /// Gravity (`hooks.gravity()`).
    fn gravity(&self) -> f64 {
        crate::q2_foundation::Q2_GRAVITY
    }
    /// Max clients.
    fn max_clients(&self) -> usize {
        16
    }
    /// Deathmatch flag word.
    fn deathmatch_flags(&self) -> i32;
    /// Deathmatch flag write (`setDeathmatchFlags`).
    fn set_deathmatch_flags(&mut self, flags: i32);
    /// Deathmatch mode.
    fn deathmatch_mode(&self) -> bool;
    /// Live players.
    fn players(&self) -> Vec<quake_contracts::identity::ActorId>;
    /// Actor authority is live.
    fn is_live(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Actor is a player.
    fn is_player(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Entity snapshot (`game.entity(actor)`).
    fn entity(&self, actor: &quake_contracts::identity::ActorId) -> Option<Q2MpEntity>;
    /// Create a runtime entity (`game.create(classname)`).
    fn create(&mut self, classname: &str) -> quake_contracts::identity::ActorId;
    /// Remove an entity (`game.remove(entity)`).
    fn remove(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Reschedule visibility (`game.show(entity)`).
    fn show(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Schedule a think (`game.schedule(entity, delay, think)`).
    fn schedule(&mut self, actor: &quake_contracts::identity::ActorId, delay: f64, think: &str);
    /// Cancel a think (`game.cancel(entity)`).
    fn cancel(&mut self, actor: &quake_contracts::identity::ActorId);
    /// All live entities with a classname.
    fn find_classname(&self, classname: &str) -> Vec<quake_contracts::identity::ActorId>;
    /// All live entities sharing a targetname.
    fn find_targetname(&self, name: &str) -> Vec<quake_contracts::identity::ActorId>;
    /// Solid write (`game.solid(entity, solid)`).
    fn set_solid(&mut self, actor: &quake_contracts::identity::ActorId, solid: &str);
    /// Motion write (`game.motion(entity, motion)`).
    fn set_motion(&mut self, actor: &quake_contracts::identity::ActorId, motion: &str);
    /// Visibility write.
    fn set_visible(&mut self, actor: &quake_contracts::identity::ActorId, visible: bool);
    /// Origin write (`game.move(entity, { origin })`).
    fn set_origin(&mut self, actor: &quake_contracts::identity::ActorId, origin: [f64; 3]);
    /// Full move write (origin/velocity/bounds) (`game.move`).
    fn move_entity(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        origin: [f64; 3],
        velocity: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
    );
    /// Velocity write.
    fn set_velocity(&mut self, actor: &quake_contracts::identity::ActorId, velocity: [f64; 3]);
    /// Frame write.
    fn set_frame(&mut self, actor: &quake_contracts::identity::ActorId, frame: i32);
    /// Model write.
    fn set_model(&mut self, actor: &quake_contracts::identity::ActorId, model: &str);
    /// Third model write (carried flag).
    fn set_model3(&mut self, actor: &quake_contracts::identity::ActorId, model: &str);
    /// Effects write.
    fn set_effects(&mut self, actor: &quake_contracts::identity::ActorId, effects: i32);
    /// Render-flag write.
    fn set_render_flags(&mut self, actor: &quake_contracts::identity::ActorId, flags: i32);
    /// Server-flag write.
    fn set_server_flags(&mut self, actor: &quake_contracts::identity::ActorId, flags: i32);
    /// Spawnflags write.
    fn set_spawnflags(&mut self, actor: &quake_contracts::identity::ActorId, flags: i32);
    /// Owner write.
    fn set_owner(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        owner: Option<&quake_contracts::identity::ActorId>,
    );
    /// Timestamp write (drop/return clocks).
    fn set_timestamp(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Count write (`entity.count`).
    fn set_count(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Home position write (`entity.pos1`).
    fn set_pos1(&mut self, actor: &quake_contracts::identity::ActorId, value: [f64; 3]);
    /// Home angles write (`entity.pos2`).
    fn set_pos2(&mut self, actor: &quake_contracts::identity::ActorId, value: [f64; 3]);
    /// Target-name write (teleporter targets).
    fn set_targetname(&mut self, actor: &quake_contracts::identity::ActorId, value: &str);
    /// Target write.
    fn set_target(&mut self, actor: &quake_contracts::identity::ActorId, value: &str);
    /// Damage write (plasma goop).
    fn set_damage(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Clip-mask write (plasma goop).
    fn set_clip_mask(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Loop-sound write (plasma goop).
    fn set_sound(&mut self, actor: &quake_contracts::identity::ActorId, value: &str);
    /// Touch-callback write (`entity.touch`).
    fn set_touch(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        touch: Option<&str>,
    );
    /// Classname write (LMCTF flag-spot rename).
    fn set_classname(&mut self, actor: &quake_contracts::identity::ActorId, classname: &str);
    /// Enemy write (teleporter sound slot).
    fn set_enemy(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        enemy: Option<&quake_contracts::identity::ActorId>,
    );
    /// Angles write (teleporter touch move).
    fn set_angles(&mut self, actor: &quake_contracts::identity::ActorId, value: [f64; 3]);
    /// Entity skin write (banner `entity.skin`).
    fn set_entity_skin(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Use-targets firing (`game.useTargets(entity, user)`).
    fn use_targets(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        user: &quake_contracts::identity::ActorId,
    );
    /// Trace (`host.trace`).
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        ignore: Option<&quake_contracts::identity::ActorId>,
        mask: i32,
    ) -> Q2MpTrace;
    /// Point contents (`host.pointContents`).
    fn point_contents(&self, point: [f64; 3]) -> i32;
    /// Inline-model bounds (`host.inlineModelBounds`).
    fn inline_model_bounds(&self, model: i32) -> Option<([f64; 3], [f64; 3])>;
    /// Player view angles (`host.playerViewState`).
    fn player_view_angles(&self, actor: &quake_contracts::identity::ActorId) -> [f64; 3];
    // --- Shared player reads/writes (`hooks.player(actor)`) ---

    /// Display name (`ctfName` / `lmctfName`).
    fn player_name(&self, actor: &quake_contracts::identity::ActorId) -> String;
    /// Slot index.
    fn player_slot(&self, actor: &quake_contracts::identity::ActorId) -> i32;
    /// Shared score.
    fn player_score(&self, actor: &quake_contracts::identity::ActorId) -> i32;
    /// Score add (`ctfScore` / `lmctfScore`).
    fn add_score(&mut self, actor: &quake_contracts::identity::ActorId, amount: i32);
    /// Score write (match start / team switch resets).
    fn set_score(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Connected flag.
    fn player_connected(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Spectator flag.
    fn player_spectator(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Requested-spectator flag.
    fn player_requested_spectator(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Dead flag.
    fn player_dead(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Noclip flag.
    fn player_noclip(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// God flag.
    fn player_god(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Ping.
    fn player_ping(&self, actor: &quake_contracts::identity::ActorId) -> i32;
    /// Entered-at clock (playerlist minutes).
    fn player_entered_at(&self, actor: &quake_contracts::identity::ActorId) -> f64;
    /// Skin (`userinfo skin` base for `assignSkin`).
    fn player_skin(&self, actor: &quake_contracts::identity::ActorId) -> String;
    /// Userinfo string.
    fn player_userinfo(&self, actor: &quake_contracts::identity::ActorId) -> String;
    /// Native Q2 weapons flag (grapple regive).
    fn player_use_q2_weapons(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Spectator write.
    fn set_spectator(&mut self, actor: &quake_contracts::identity::ActorId, value: bool);
    /// Noclip write.
    fn set_noclip(&mut self, actor: &quake_contracts::identity::ActorId, value: bool);
    /// God write.
    fn set_god(&mut self, actor: &quake_contracts::identity::ActorId, value: bool);
    /// Dead write (match start parks players dead).
    fn set_dead(&mut self, actor: &quake_contracts::identity::ActorId, value: bool);
    /// Respawn clock.
    fn player_respawn_time(&self, actor: &quake_contracts::identity::ActorId) -> f64;
    /// Respawn-clock write.
    fn set_respawn_time(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Scoreboard toggle (`score`/`help` commands).
    fn player_show_scores(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Scoreboard toggle write.
    fn set_show_scores(&mut self, actor: &quake_contracts::identity::ActorId, value: bool);
    /// Skin write (`setSkin`).
    fn set_skin(&mut self, actor: &quake_contracts::identity::ActorId, skin: &str);
    /// Player spawn (`spawnPlayer` hook).
    fn spawn_player(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Observer body (`observer` hook).
    fn observer(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Teleport hook.
    fn teleport(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        origin: [f64; 3],
        angles: [f64; 3],
        velocity: [f64; 3],
    );
    /// Chase-camera hook.
    fn chase(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Kill-box (`q2KillBox`).
    fn kill_box(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Body link (`game.link`).
    fn link(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Body unlink (`host.bodies.unlink`).
    fn unlink(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Combat traits (`combat.setTraits`): team name, damage guard and
    /// invulnerability. `team: None` clears the team.
    fn set_combat_traits(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        team: Option<&str>,
        can_take_damage: bool,
        invulnerable: bool,
    );
    /// Health read (`combat.read`).
    fn health(&self, actor: &quake_contracts::identity::ActorId) -> i32;
    /// Health write.
    fn set_health(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Regular armor `(kind, points)` (`combat.read.armor.regular`).
    fn armor(&self, actor: &quake_contracts::identity::ActorId) -> (String, i32);
    /// Powered armor `(kind, cells)` (`combat.read.armor.powered`); None
    /// means no power armor.
    fn powered_armor(&self, actor: &quake_contracts::identity::ActorId) -> Option<(String, i32)>;
    /// Armor-points write.
    fn set_armor_points(&mut self, actor: &quake_contracts::identity::ActorId, value: i32);
    /// Jacket-armor write (`setRegularArmor`).
    fn set_armor_jacket(&mut self, actor: &quake_contracts::identity::ActorId, points: i32);
    // --- Inventory (`host.inventory`) ---

    /// Inventory count (`inventory.count`).
    fn inventory_count(&self, actor: &quake_contracts::identity::ActorId, item: &str) -> i32;
    /// Inventory give (`inventory.give`).
    fn inventory_give(&mut self, actor: &quake_contracts::identity::ActorId, item: &str, count: i32);
    /// Inventory consume (`inventory.consume`).
    fn inventory_consume(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        item: &str,
        count: i32,
    );
    /// Inventory configure (`inventory.configure`).
    fn inventory_configure(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        item: &str,
        count: i32,
        capacity: i32,
    );
    /// Source-counter adjust (plasma cells).
    fn adjust_source_counter(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        item: &str,
        amount: i32,
    );
    /// Ammo change hook.
    fn ammo_changed(&mut self, actor: &quake_contracts::identity::ActorId, item: &str);
    /// Item display name (`items.itemName`).
    fn item_name(&self, classname: &str) -> Option<String>;
    /// Silencer shots (`weapons.silencerShots`).
    fn silencer_shots(&self, _actor: &quake_contracts::identity::ActorId) -> i32 {
        0
    }
    /// Quad-until clock (powerups).
    fn quad_until(&self, _actor: &quake_contracts::identity::ActorId) -> f64 {
        0.0
    }
    /// Selected weapon name (team chat `%w`).
    fn selected_weapon(&self, actor: &quake_contracts::identity::ActorId) -> Option<String> {
        let _ = actor;
        None
    }
    // --- Emits, damage, level (`host.emit` / `game.damage` / `endLevel`) ---

    /// `print` emit (`ctfPrint` / `lmctfPrint`). `level` is high/medium/chat.
    fn print(
        &mut self,
        text: &str,
        target: Option<&quake_contracts::identity::ActorId>,
        level: &str,
    );
    /// `centerprint` emit.
    fn centerprint(&mut self, actor: &quake_contracts::identity::ActorId, text: &str);
    /// Entity sound (`game.sound(entity, path, channel, volume, attenuation)`).
    fn entity_sound(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: i32,
    );
    /// Positional sound emit (`host.emit` sound).
    fn sound_at(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        origin: [f64; 3],
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: i32,
        reliable: bool,
    );
    /// Entity-event emit (`host.emit` entity-event / event 6 teleporter).
    fn entity_event(&mut self, actor: &quake_contracts::identity::ActorId, event: i32);
    /// Pickup emit.
    fn pickup_emit(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        item: &str,
        name: &str,
        icon: &str,
    );
    /// Match-status emit.
    fn emit_match_status(&mut self, text: &str);
    /// CTF menu emit.
    fn emit_menu_ctf(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        title: &str,
        entries: &[(String, Option<String>)],
    );
    /// LMCTF menu emit.
    fn emit_menu_lmctf(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        title: &str,
        entries: &[(String, Option<String>)],
    );
    /// CTF HUD emit.
    fn emit_hud_ctf(&mut self, actor: &quake_contracts::identity::ActorId, view: &CtfHudView);
    /// CTF scoreboard emit.
    fn emit_scoreboard_ctf(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        view: &CtfScoreboardView,
    );
    /// LMCTF scoreboard emit.
    fn emit_scoreboard_lmctf(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        rows: &[MpScoreRow],
        layout: &str,
    );
    /// Admin-settings emit.
    fn emit_admin_settings(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        settings: &CtfAdminSettings,
    );
    /// Score-log emit (`lmctfScore`).
    fn emit_score_log(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        victim: Option<&quake_contracts::identity::ActorId>,
        name: &str,
        amount: i32,
        seconds: f64,
    );
    /// Generic effect emit (capture explosion / plasma sparks).
    fn emit_effect(
        &mut self,
        effect: &str,
        origin: [f64; 3],
        direction: [f64; 3],
        count: i32,
        color: i32,
    );
    /// Grapple-cable emit is grapple-owned; the orchestrator never calls this
    /// from the flag/match/tech paths. `grapple_cable` is a documented no-op
    /// default so shared hosts compile without the grapple layer.
    fn grapple_cable(
        &mut self,
        _actor: &quake_contracts::identity::ActorId,
        _start: [f64; 3],
        _end: [f64; 3],
        _offset: [f64; 3],
    ) {
    }
    /// Damage (`game.damage`).
    fn damage(
        &mut self,
        target: &quake_contracts::identity::ActorId,
        attacker: Option<&quake_contracts::identity::ActorId>,
        inflictor: Option<&quake_contracts::identity::ActorId>,
        amount: f64,
        means: i32,
        flags: i32,
    );
    /// Radius damage (plasma impact).
    fn radius_damage(
        &mut self,
        owner: Option<&quake_contracts::identity::ActorId>,
        amount: f64,
        means: i32,
        item: &str,
    );
    /// Player noise (`weapons.playerNoise`).
    fn player_noise(
        &mut self,
        owner: &quake_contracts::identity::ActorId,
        origin: [f64; 3],
        kind: &str,
    );
    /// End level (`hooks.endLevel`).
    fn end_level(&mut self, map: Option<String>);
    /// Kick (`hooks.kick`).
    fn kick(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Team-chat gate (`hooks.chatAllowed`).
    fn chat_allowed(&self, actor: &quake_contracts::identity::ActorId) -> bool {
        let _ = actor;
        true
    }
    /// Diagnostic line (`host.diagnostic`).
    fn diagnostic(&mut self, message: String);
    /// Inventory drop (`items.drop`): drops one count of `item` from the
    /// player as a world entity; `player_death` selects the death path.
    fn drop_item(
        &mut self,
        player: &quake_contracts::identity::ActorId,
        item: &str,
        player_death: bool,
    ) -> Option<quake_contracts::identity::ActorId>;
    /// Item respawn (`q2_items_respawn` callback): respawns one timed-out
    /// item entity now.
    fn respawn_item(&mut self, actor: &quake_contracts::identity::ActorId);
    /// Can-take-damage read (`combat.read`).
    fn can_take_damage(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    /// Damage-pitch write (plasma recoil).
    fn set_damage_pitch(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Damage-roll write (plasma recoil).
    fn set_damage_roll(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Damage-time write (plasma recoil).
    fn set_damage_time(&mut self, actor: &quake_contracts::identity::ActorId, value: f64);
    /// Weapon kick (`weapons.kick`): velocity + pitch recoil.
    fn weapon_kick(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        velocity: [f64; 3],
        pitch: f64,
    );
}

#[cfg(test)]
mod q2_mp_ctf_live_tests {
    use super::*;

    #[test]
    fn flag_spawns() {
        assert_eq!(flag_team_for("item_flag_team1"), Some(1));
        assert_eq!(flag_team_for("item_flag_team2"), Some(2));
        assert_eq!(flag_team_for("item_nope"), None);
        let red = flag_spawn("item_flag_team1").unwrap();
        assert_eq!(red.team, 1);
        assert_eq!(red.model, "players/male/flag1.md2");
        assert_eq!(red.effect, 0x40000);
        assert_eq!(red.frame, 173);
        assert_eq!(red.render, 512);
        assert_eq!(red.setup_delay_frames, 2);
        assert_eq!(red.animate_period, 0.1);
        assert_eq!(flag_state(true, true), FlagState::Dropped);
        assert_eq!(flag_state(false, true), FlagState::Base);
        assert_eq!(flag_state(false, false), FlagState::Taken);
        assert_eq!(flag_classnames().len(), 2);
    }

    #[test]
    fn flag_touch_branches() {
        // Gated phases and spectators never resolve.
        assert_eq!(flag_touch(1, 1, true, false, true, true, false), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 2, false, false, true, false, true), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 0, false, false, true, false, false), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 2, false, false, false, false, false), FlagTouchOutcome::Ignore);
        // Own team: return a loose flag, touch targets, or capture.
        assert_eq!(flag_touch(1, 1, true, false, true, false, false), FlagTouchOutcome::Return);
        assert_eq!(flag_touch(1, 1, false, false, true, false, false), FlagTouchOutcome::Targets);
        assert_eq!(flag_touch(1, 1, false, true, true, false, false), FlagTouchOutcome::Capture);
        // Enemy team: pick up once, then carry.
        assert_eq!(flag_touch(1, 2, false, false, true, false, false), FlagTouchOutcome::Pickup);
        assert_eq!(flag_touch(1, 2, false, true, true, false, false), FlagTouchOutcome::Ignore);
        assert_eq!(FLAG_RETURN_SCORE, 1);
        assert_eq!(FLAG_CAPTURE_SCORE, 15);
        assert_eq!(FLAG_TEAMMATE_ASSIST_SCORE, 10);
        assert!(!flag_drop_touch_allowed(true, 100.0, 98.5));
        assert!(!flag_drop_touch_allowed(true, 101.0, 100.0));
        assert!(flag_drop_touch_allowed(false, 100.0, 100.0));
        assert_eq!(
            register_flag(&["item_flag_team1"], "item_flag_team1"),
            Err("Q2 CTF flag already registered: item_flag_team1".to_string())
        );
        assert_eq!(register_flag(&[], "item_flag_team1"), Ok(()));
        assert_eq!(
            register_flag(&[], "item_nope"),
            Err("Q2 CTF flag is not registered: item_nope".to_string())
        );
    }

    #[test]
    fn rune_dispatch() {
        let haste = rune_spawn("haste_rune").unwrap();
        assert_eq!(haste.bit, 4);
        assert_eq!(haste.name, "Haste Artifact");
        assert_eq!(rune_spawn("item_nope"), None);
        assert_eq!(rune_classnames().len(), 5);
        let vampire = rune_spawn("vampire_rune").unwrap();
        assert_eq!(vampire.count, 16);
        assert_eq!(vampire.effects, 0x400);
        assert_eq!(vampire.render, 1024);
        assert_eq!(vampire.spawnflags, 0x10000);
        assert_eq!(rune_spawn("damage_rune").unwrap().effects, 0);
        assert_eq!(rune_damage(Some("damage"), 10.0), 17.0);
        assert_eq!(rune_damage(Some("haste"), 10.0), 10.0);
        assert_eq!(rune_damage(None, 10.0), 10.0);
        assert!(rune_touch_allowed(false, true));
        assert!(rune_touch_allowed(false, false));
        assert!(!rune_touch_allowed(true, true));
        assert!(rune_touch_allowed(true, false));
        assert_eq!(
            register_rune(&["haste_rune"], "haste_rune"),
            Err("Q2 LMCTF rune already registered: haste_rune".to_string())
        );
        assert_eq!(register_rune(&[], "haste_rune"), Ok(()));
    }
}

#[cfg(test)]
mod q2_mp_ctf_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(CTF_FLAGS.len(), 2);
        assert_eq!(CTF_FLAGS[0].3, "players/male/flag1.md2");
        assert_eq!(CTF_FLAGS[1].5, 0x80000);
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(9), "UNKNOWN");
        assert_eq!(carried_flag(1, 0), Some(1));
        assert_eq!(carried_flag(0, 2), Some(2));
        assert_eq!(carried_flag(0, 0), None);
    }

    #[test]
    fn runes() {
        assert_eq!(LMCTF_RUNES.len(), 5);
        assert_eq!(LMCTF_DEFAULT_RUNES, 15);
        assert_eq!(rune_by_kind("damage").map(|rune| rune.1), Some(1));
        assert_eq!(rune_by_kind("vampire").map(|rune| rune.1), Some(16));
        assert_eq!(rune_by_kind("nope"), None);
        assert_eq!(rune_mask(&["damage", "haste", "regen"]), 13);
        assert_eq!(rune_mask(&[]), 0);
    }
}
