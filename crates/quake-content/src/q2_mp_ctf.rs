// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 multiplayer CTF tables. Pure core of
//! `src/content/q2/multiplayer/ctf/types.ts`, `lmctf/types.ts`.

use crate::q2_callbacks::CallbackFamily;
use crate::q2_runtime::{
    Q2BodyChanges, Q2CombatState, Q2Foundation, Q2Host, Q2PresentationEvent, Q2TraceRequest,
};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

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
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, 1.0 / len)
    }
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

/// Touch contact (`contracts/world.ts` `TouchContact` + the backing
/// `TraceResult` fraction): the plane normal the impact step reads
/// (`contact.plane?.normal ?? zero`), the surface triple
/// (`contact.surface?.{name,nativeFlags,nativeValue}`), and the trace
/// fraction/end. A missing plane/surface is the TS `null` leg
/// (`None` / zero flags), so the default is an unblocked world touch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2MpTouchContact {
    /// Other actor (`TouchContact.other`); `None` for a world touch.
    pub other: Option<quake_contracts::identity::ActorId>,
    /// Plane normal (`TouchContact.plane.normal`); `None` = no plane.
    pub plane_normal: Option<[f64; 3]>,
    /// Plane distance (`TouchContact.plane.distance`).
    pub plane_distance: f64,
    /// Surface name (`TouchContact.surface.name`).
    pub surface_name: Option<String>,
    /// Surface flags (`TouchContact.surface.nativeFlags`; the
    /// `& 4` no-impact gate in `LmctfWeapons::impact` reads this).
    pub surface_flags: i32,
    /// Surface value (`TouchContact.surface.nativeValue`).
    pub surface_value: i32,
    /// Trace fraction (`TraceResult.fraction`; `1.0` = no hit).
    pub fraction: f64,
    /// Stopped trace end (`TraceResult.end`).
    pub end: [f64; 3],
}

impl Q2MpTouchContact {
    /// Plane normal or zero (`contact.plane?.normal ?? zero`).
    pub fn normal_or_zero(&self) -> [f64; 3] {
        self.plane_normal.unwrap_or([0.0, 0.0, 0.0])
    }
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
    fn set_touch(&mut self, actor: &quake_contracts::identity::ActorId, touch: Option<&str>);
    /// Die-callback write (`entity.die`).
    fn set_die(&mut self, _actor: &quake_contracts::identity::ActorId, _die: Option<&str>) {}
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
    /// Box trace (`gi.trace(start, mins, maxs, end, ignore, mask)`).
    fn trace_box(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        _bounds_min: [f64; 3],
        _bounds_max: [f64; 3],
        ignore: Option<&quake_contracts::identity::ActorId>,
        mask: i32,
    ) -> Q2MpTrace {
        self.trace(start, end, ignore, mask)
    }
    /// Actual worn Q2 armor item classname (`item_armor_body`/`combat`/`jacket`) for CTF `%a`.
    fn worn_armor_classname(&self, actor: &quake_contracts::identity::ActorId) -> Option<String> {
        for class in [
            "q2:item_armor_body",
            "q2:item_armor_combat",
            "q2:item_armor_jacket",
        ] {
            if self.inventory_count(actor, class) > 0 {
                return Some(class.to_string());
            }
        }
        None
    }
    /// Sync `oldvelocity` (LMCTF grapple fall-damage suppression).
    fn set_old_velocity(
        &mut self,
        _actor: &quake_contracts::identity::ActorId,
        _velocity: [f64; 3],
    ) {
    }
    /// Override entity gravity (`want_funky_gravity` / LMCTF grapple hang).
    fn set_gravity(&mut self, _actor: &quake_contracts::identity::ActorId, _gravity: f64) {}
    /// Whether the entity currently has a ground entity (`groundentity != NULL`).
    fn is_grounded(&self, _actor: &quake_contracts::identity::ActorId) -> bool {
        false
    }
    /// Set pmove hold timer and flags (`ps.pmove.pm_time` / `ps.pmove.pm_flags`).
    fn set_pm_time(
        &mut self,
        _actor: &quake_contracts::identity::ActorId,
        _pm_time: i32,
        _pm_flags: i32,
    ) {
    }
    /// Send a stuffed client console command (`ForceCommand` / `svc_stufftext`).
    fn stuff_command(&mut self, _actor: &quake_contracts::identity::ActorId, _command: &str) {}
    /// Read an entity's `message` field (e.g. `info_position.message`).
    fn entity_message(&self, _actor: &quake_contracts::identity::ActorId) -> String {
        String::new()
    }
    /// Write an entity's `message` field (e.g. `SP_info_position`).
    fn set_entity_message(&mut self, _actor: &quake_contracts::identity::ActorId, _message: &str) {}
    /// Touch contact for a `self`/`other` pair (`TouchContact` +
    /// trace fraction). Defaulted to an unblocked world touch
    /// (fraction `1.0`, zero surface, no plane) so existing
    /// implementors keep compiling; [`LiveMpHost`] overrides it to
    /// supply the foundation trace fraction/end where the host
    /// exposes them. Plasma `reflect`/`spread` touches read
    /// `surface_flags`/`normal_or_zero()` off this seam to run
    /// `LmctfWeapons::impact`.
    fn touch_contact(
        &self,
        _actor: &quake_contracts::identity::ActorId,
        other: &quake_contracts::identity::ActorId,
    ) -> Q2MpTouchContact {
        Q2MpTouchContact {
            other: Some(other.clone()),
            fraction: 1.0,
            ..Q2MpTouchContact::default()
        }
    }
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
    fn inventory_give(
        &mut self,
        actor: &quake_contracts::identity::ActorId,
        item: &str,
        count: i32,
    );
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
    /// Damage with explicit knockback (`T_Damage(..., kick, ...)`).
    #[allow(clippy::too_many_arguments)]
    fn damage_with_kick(
        &mut self,
        target: &quake_contracts::identity::ActorId,
        attacker: Option<&quake_contracts::identity::ActorId>,
        inflictor: Option<&quake_contracts::identity::ActorId>,
        amount: f64,
        _knockback: f64,
        means: i32,
        flags: i32,
    ) {
        self.damage(target, attacker, inflictor, amount, means, flags);
    }
    /// Radius damage (plasma impact).
    fn radius_damage(
        &mut self,
        owner: Option<&quake_contracts::identity::ActorId>,
        amount: f64,
        means: i32,
        item: &str,
    );
    /// Radius damage centered on `inflictor` with explicit `radius` (`T_RadiusDamage`).
    fn radius_damage_at(
        &mut self,
        _inflictor: &quake_contracts::identity::ActorId,
        owner: Option<&quake_contracts::identity::ActorId>,
        amount: f64,
        _radius: f64,
        means: i32,
        item: &str,
    ) {
        self.radius_damage(owner, amount, means, item);
    }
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
    /// `game.sourceCallbacks.register(this.callbacks)`: register the
    /// MP callback names (CTF/LMCTF/deathball `callbacks` getters).
    /// Deathball `spawn` calls this on every deathball spawn
    /// (`missionpacks/modes/deathball.ts`: `game.sourceCallbacks.register`).
    /// Defaulted to a no-op like `MineLiveHost` / `DabeamLiveHost`;
    /// [`LiveMpHost`] overrides it to register into `Q2Foundation`.
    fn register_callbacks(&mut self) {}
}

// ---------------------------------------------------------------------------
// Concrete host (`LivePainHost` / `LiveMg3ItemHost` shape): `Q2MpHost`
// over `Q2Foundation<H>` entity/body tables + `Q2Host` clock/schedule/
// registry/combat/presentation ports. Entity-visible state lives in
// `Q2Foundation::entities` (body fields through `move_body_full` so the
// shared body table stays in sync); inventory, armor points and combat
// traits live in local tables because the foundation owns no inventory
// or armor-points store.
// ---------------------------------------------------------------------------

/// Inventory capacity for single-count items (flags/runes).
fn mp_item_capacity(item: &str) -> i32 {
    if CTF_FLAGS.iter().any(|entry| entry.2 == item)
        || LMCTF_RUNES.iter().any(|entry| entry.3 == item)
    {
        1
    } else {
        100
    }
}

/// Classname for a dropped inventory item (`flag`/`rune` tables first).
fn mp_item_classname(item: &str) -> Option<&'static str> {
    for entry in CTF_FLAGS {
        if entry.2 == item {
            return Some(entry.1);
        }
    }
    for entry in LMCTF_RUNES {
        if entry.3 == item {
            return Some(entry.2);
        }
    }
    None
}

/// Model for a dropped item from the flag/rune tables, if known.
fn mp_item_model(item: &str) -> Option<&'static str> {
    for entry in CTF_FLAGS {
        if entry.2 == item {
            return Some(entry.3);
        }
    }
    for entry in LMCTF_RUNES {
        if entry.3 == item {
            return Some(entry.4);
        }
    }
    None
}

/// Borrowed [`LiveMpHost`]: the concrete `Q2MpHost` over
/// [`Q2Foundation`].
pub struct LiveMpHost<'a, H: Q2Host> {
    /// Live foundation world.
    pub game: &'a mut Q2Foundation<H>,
    inventory: HashMap<(ActorId, String), (i32, i32)>,
    armor: HashMap<ActorId, (String, i32)>,
    powered: HashMap<ActorId, (String, i32)>,
    traits: HashMap<ActorId, (Option<String>, bool, bool)>,
    deathmatch_flags: Option<i32>,
    end_level_map: Option<Option<String>>,
    kicked: Vec<ActorId>,
}

impl<'a, H: Q2Host> LiveMpHost<'a, H> {
    /// Wrap a live foundation world.
    pub fn new(game: &'a mut Q2Foundation<H>) -> Self {
        Self {
            game,
            inventory: HashMap::new(),
            armor: HashMap::new(),
            powered: HashMap::new(),
            traits: HashMap::new(),
            deathmatch_flags: None,
            end_level_map: None,
            kicked: Vec::new(),
        }
    }

    /// Actors kicked through [`Q2MpHost::kick`] (host-bound).
    pub fn kicked(&self) -> &[ActorId] {
        &self.kicked
    }

    /// Last map passed to [`Q2MpHost::end_level`], `None` before any call.
    pub fn end_level_map(&self) -> Option<Option<&str>> {
        self.end_level_map.as_ref().map(|map| map.as_deref())
    }

    fn player_field<T>(
        &self,
        actor: &ActorId,
        read: impl FnOnce(&crate::q2_player_rules::Q2PlayerState) -> T,
        fallback: T,
    ) -> T {
        self.game
            .entity(actor)
            .and_then(|entity| entity.player.as_ref())
            .map(|player| read(&player.state))
            .unwrap_or(fallback)
    }

    fn set_player_field(
        &mut self,
        actor: &ActorId,
        write: impl FnOnce(&mut crate::q2_player_rules::Q2PlayerState),
    ) {
        if let Some(entity) = self.game.entity_mut(actor) {
            if let Some(player) = &mut entity.player {
                write(&mut player.state);
            }
        }
    }

    fn sync_combat_kind(&mut self, actor: &ActorId) {
        let regular = self.armor.get(actor).map(|entry| entry.0.clone());
        let powered = self.powered.get(actor).map(|entry| entry.0.clone());
        if let Some(mut state) = self.game.host().combat_read(actor) {
            if let Some(kind) = regular {
                state.armor_regular = kind;
            }
            if let Some(kind) = powered {
                state.armor_powered = kind;
            }
            if let Some(owned) = self.game.entity(actor).map(|entity| entity.actor.clone()) {
                self.game.host_mut().combat_create(&owned, &state);
            }
        }
    }

    fn ctf_event(&mut self, text: String) {
        self.game.host_mut().emit_event(text);
    }

    fn body_origin(&self, actor: &ActorId) -> [f64; 3] {
        self.game
            .body_state(actor)
            .map(|state| state.origin)
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn body_velocity(&self, actor: &ActorId) -> [f64; 3] {
        self.game
            .body_state(actor)
            .map(|state| state.velocity)
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn inv_key(actor: &ActorId, item: &str) -> (ActorId, String) {
        (actor.clone(), item.to_string())
    }
}

impl<H: Q2Host> Q2MpHost for LiveMpHost<'_, H> {
    fn now(&self) -> f64 {
        self.game.host().now()
    }

    fn random(&mut self) -> f64 {
        self.game.host_mut().random()
    }

    fn frame_seconds(&self) -> f64 {
        self.game.host().frame_seconds()
    }

    fn gravity(&self) -> f64 {
        self.game.host().gravity()
    }

    fn max_clients(&self) -> usize {
        self.game.options().max_clients.max(0) as usize
    }

    fn deathmatch_flags(&self) -> i32 {
        self.deathmatch_flags
            .unwrap_or(self.game.options().deathmatch_flags)
    }

    fn set_deathmatch_flags(&mut self, flags: i32) {
        self.deathmatch_flags = Some(flags);
    }

    fn deathmatch_mode(&self) -> bool {
        self.game.options().deathmatch()
    }

    fn players(&self) -> Vec<ActorId> {
        self.game
            .entity_actors()
            .into_iter()
            .filter(|id| {
                self.game
                    .entity(id)
                    .map(|entity| {
                        entity.classname == "player"
                            && entity
                                .player
                                .as_ref()
                                .map(|player| player.state.connected)
                                .unwrap_or(false)
                    })
                    .unwrap_or(false)
            })
            .collect()
    }

    fn is_live(&self, actor: &ActorId) -> bool {
        self.game.actor_live(actor)
    }

    fn is_player(&self, actor: &ActorId) -> bool {
        self.game.host().is_player(actor)
            || self
                .game
                .entity(actor)
                .map(|entity| entity.classname == "player")
                .unwrap_or(false)
    }

    fn entity(&self, actor: &ActorId) -> Option<Q2MpEntity> {
        let entity = self.game.entity(actor)?;
        let body = self.game.body_state(actor);
        Some(Q2MpEntity {
            classname: entity.classname.clone(),
            origin: body
                .as_ref()
                .map(|state| state.origin)
                .unwrap_or(entity.origin),
            angles: body
                .as_ref()
                .map(|state| state.angles)
                .unwrap_or(entity.angles),
            velocity: body
                .as_ref()
                .map(|state| state.velocity)
                .unwrap_or(entity.velocity),
            pos1: entity.plat_top,
            pos2: entity.plat_bottom,
            solid: entity.solid.clone(),
            motion: entity.motion.clone(),
            visible: entity.visible,
            frame: entity.frame,
            model: entity.model.clone(),
            model3: entity.model3.clone(),
            effects: entity.effects,
            render_flags: entity.render_flags,
            server_flags: entity.server_flags,
            spawnflags: entity.spawnflags,
            owner: entity.owner.clone(),
            timestamp: entity.timestamp,
            count: entity.count,
            target: entity.target.clone(),
            targetname: entity.targetname.clone(),
            damage: entity.damage as f64,
            clip_mask: entity.clip_mask,
            sound: entity.sound.clone(),
            max_health: entity.max_health,
            view_height: entity.view_height,
            bounds_min: body
                .as_ref()
                .map(|state| state.bounds_min)
                .unwrap_or(entity.bounds_min),
            bounds_max: body
                .as_ref()
                .map(|state| state.bounds_max)
                .unwrap_or(entity.bounds_max),
            enemy: entity.enemy.clone(),
        })
    }

    fn create(&mut self, classname: &str) -> ActorId {
        self.game.create(classname, Vec::new())
    }

    fn remove(&mut self, actor: &ActorId) {
        self.game.remove(actor);
    }

    fn show(&mut self, actor: &ActorId) {
        self.game.show(actor);
    }

    fn schedule(&mut self, actor: &ActorId, delay: f64, think: &str) {
        self.game.schedule(actor, delay, think);
    }

    fn cancel(&mut self, actor: &ActorId) {
        self.game.cancel(actor);
    }

    fn find_classname(&self, classname: &str) -> Vec<ActorId> {
        self.game
            .entity_actors()
            .into_iter()
            .filter(|id| {
                self.game
                    .entity(id)
                    .map(|entity| entity.classname == classname)
                    .unwrap_or(false)
            })
            .collect()
    }

    fn find_targetname(&self, name: &str) -> Vec<ActorId> {
        self.game.targets(name)
    }

    fn set_solid(&mut self, actor: &ActorId, solid: &str) {
        self.game.solid(actor, solid);
    }

    fn set_motion(&mut self, actor: &ActorId, motion: &str) {
        self.game.motion(actor, motion);
    }

    fn set_visible(&mut self, actor: &ActorId, visible: bool) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.visible = visible;
        }
    }

    fn set_origin(&mut self, actor: &ActorId, origin: [f64; 3]) {
        self.game.move_body_full(
            actor,
            Q2BodyChanges {
                origin: Some(origin),
                ..Q2BodyChanges::default()
            },
            false,
        );
    }

    fn move_entity(
        &mut self,
        actor: &ActorId,
        origin: [f64; 3],
        velocity: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
    ) {
        self.game.move_body_full(
            actor,
            Q2BodyChanges {
                origin: Some(origin),
                velocity: Some(velocity),
                bounds: Some((bounds_min, bounds_max)),
                ..Q2BodyChanges::default()
            },
            false,
        );
    }

    fn set_velocity(&mut self, actor: &ActorId, velocity: [f64; 3]) {
        self.game.move_body_full(
            actor,
            Q2BodyChanges {
                velocity: Some(velocity),
                ..Q2BodyChanges::default()
            },
            false,
        );
    }

    fn set_frame(&mut self, actor: &ActorId, frame: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.frame = frame;
        }
    }

    fn set_model(&mut self, actor: &ActorId, model: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.model = model.to_string();
        }
    }

    fn set_model3(&mut self, actor: &ActorId, model: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.model3 = model.to_string();
        }
    }

    fn set_effects(&mut self, actor: &ActorId, effects: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.effects = effects;
        }
    }

    fn set_render_flags(&mut self, actor: &ActorId, flags: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.render_flags = flags;
        }
    }

    fn set_server_flags(&mut self, actor: &ActorId, flags: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.server_flags = flags;
        }
    }

    fn set_spawnflags(&mut self, actor: &ActorId, flags: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.spawnflags = flags;
        }
    }

    fn set_owner(&mut self, actor: &ActorId, owner: Option<&ActorId>) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.owner = owner.cloned();
        }
    }

    fn set_timestamp(&mut self, actor: &ActorId, value: f64) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.timestamp = value;
        }
    }

    fn set_count(&mut self, actor: &ActorId, value: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.count = value;
        }
    }

    fn set_pos1(&mut self, actor: &ActorId, value: [f64; 3]) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.plat_top = value;
        }
    }

    fn set_pos2(&mut self, actor: &ActorId, value: [f64; 3]) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.plat_bottom = value;
        }
    }

    fn set_targetname(&mut self, actor: &ActorId, value: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.targetname = value.to_string();
        }
    }

    fn set_target(&mut self, actor: &ActorId, value: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.target = value.to_string();
        }
    }

    fn set_damage(&mut self, actor: &ActorId, value: f64) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.damage = value as i32;
        }
    }

    fn set_clip_mask(&mut self, actor: &ActorId, value: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.clip_mask = value;
        }
    }

    fn set_sound(&mut self, actor: &ActorId, value: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.sound = value.to_string();
        }
    }

    fn set_touch(&mut self, actor: &ActorId, touch: Option<&str>) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.touch = touch.map(|value| value.to_string());
        }
    }

    fn set_die(&mut self, actor: &ActorId, die: Option<&str>) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.die = die.map(|value| value.to_string());
        }
    }

    fn set_classname(&mut self, actor: &ActorId, classname: &str) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.classname = classname.to_string();
            entity.spawn.classname = classname.to_string();
        }
    }

    fn set_enemy(&mut self, actor: &ActorId, enemy: Option<&ActorId>) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.enemy = enemy.cloned();
        }
    }

    fn set_angles(&mut self, actor: &ActorId, value: [f64; 3]) {
        self.game.move_body_full(
            actor,
            Q2BodyChanges {
                angles: Some(value),
                ..Q2BodyChanges::default()
            },
            false,
        );
    }

    fn set_entity_skin(&mut self, actor: &ActorId, value: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.skin = value;
        }
    }

    fn use_targets(&mut self, actor: &ActorId, user: &ActorId) {
        let _ = self.game.use_targets(actor, Some(user.clone()), false);
    }

    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        ignore: Option<&ActorId>,
        mask: i32,
    ) -> Q2MpTrace {
        let (fraction, hit) = self.game.host().trace(&Q2TraceRequest {
            start,
            end,
            bounds: None,
            ignore: ignore.cloned(),
            mask,
            exclude: Vec::new(),
        });
        let hit_actor = hit.and_then(|(slot, _)| self.game.entity_by_slot(slot));
        let hit_player = hit_actor
            .as_ref()
            .map(|id| self.is_player(id))
            .unwrap_or(false);
        let stopped = if fraction < 1.0 {
            [
                start[0] + (end[0] - start[0]) * fraction,
                start[1] + (end[1] - start[1]) * fraction,
                start[2] + (end[2] - start[2]) * fraction,
            ]
        } else {
            end
        };
        Q2MpTrace {
            end: stopped,
            fraction,
            start_solid: false,
            all_solid: fraction == 0.0 && hit.is_none(),
            hit_actor,
            hit_player,
        }
    }

    fn trace_box(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        ignore: Option<&ActorId>,
        mask: i32,
    ) -> Q2MpTrace {
        let (fraction, hit) = self.game.host().trace(&Q2TraceRequest {
            start,
            end,
            bounds: Some((bounds_min, bounds_max)),
            ignore: ignore.cloned(),
            mask,
            exclude: Vec::new(),
        });
        let hit_actor = hit.and_then(|(slot, _)| self.game.entity_by_slot(slot));
        let hit_player = hit_actor
            .as_ref()
            .map(|id| self.is_player(id))
            .unwrap_or(false);
        let stopped = if fraction < 1.0 {
            [
                start[0] + (end[0] - start[0]) * fraction,
                start[1] + (end[1] - start[1]) * fraction,
                start[2] + (end[2] - start[2]) * fraction,
            ]
        } else {
            end
        };
        Q2MpTrace {
            end: stopped,
            fraction,
            start_solid: false,
            all_solid: fraction == 0.0 && hit.is_none(),
            hit_actor,
            hit_player,
        }
    }

    fn touch_contact(&self, actor: &ActorId, other: &ActorId) -> Q2MpTouchContact {
        // `Q2Host::trace` exposes fraction + hit only, so the plane
        // and surface legs stay at the TS `null`/zero defaults; the
        // fraction/end come from the foundation trace state (one
        // frame of velocity from the body origin, masked with the
        // entity's own clip mask).
        let origin = self.body_origin(actor);
        let velocity = self.body_velocity(actor);
        let end = vadd(origin, vscale(velocity, self.frame_seconds()));
        let mask = self
            .entity(actor)
            .map(|snapshot| snapshot.clip_mask)
            .unwrap_or(0x6000003);
        let trace = self.trace(origin, end, Some(actor), mask);
        Q2MpTouchContact {
            other: Some(other.clone()),
            fraction: trace.fraction,
            end: trace.end,
            ..Q2MpTouchContact::default()
        }
    }

    fn point_contents(&self, point: [f64; 3]) -> i32 {
        self.game.host().point_contents(point)
    }

    fn inline_model_bounds(&self, model: i32) -> Option<([f64; 3], [f64; 3])> {
        self.game.host().inline_model_bounds(model)
    }

    fn player_view_angles(&self, actor: &ActorId) -> [f64; 3] {
        if let Some((view, _)) = self.game.host().player_view_state(actor) {
            return view;
        }
        self.game
            .entity(actor)
            .map(|entity| entity.angles)
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn player_name(&self, actor: &ActorId) -> String {
        let name = self.player_field(actor, |state| state.name.clone(), String::new());
        if name.is_empty() {
            "player".to_string()
        } else {
            name
        }
    }

    fn player_slot(&self, actor: &ActorId) -> i32 {
        self.game
            .entity(actor)
            .and_then(|entity| entity.player.as_ref())
            .map(|player| player.state.slot)
            .unwrap_or(actor.slot() as i32)
    }

    fn player_score(&self, actor: &ActorId) -> i32 {
        self.player_field(actor, |state| state.score, 0)
    }

    fn add_score(&mut self, actor: &ActorId, amount: i32) {
        self.set_player_field(actor, |state| state.score += amount);
    }

    fn set_score(&mut self, actor: &ActorId, value: i32) {
        self.set_player_field(actor, |state| state.score = value);
    }

    fn player_connected(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.connected, false)
    }

    fn player_spectator(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.spectator, false)
    }

    fn player_requested_spectator(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.requested_spectator, false)
    }

    fn player_dead(&self, actor: &ActorId) -> bool {
        self.game
            .entity(actor)
            .map(|entity| {
                entity.dead
                    || entity
                        .player
                        .as_ref()
                        .map(|player| player.state.dead)
                        .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    fn player_noclip(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.noclip, false)
    }

    fn player_god(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.god, false)
    }

    fn player_ping(&self, actor: &ActorId) -> i32 {
        self.player_field(actor, |state| state.ping, 0)
    }

    fn player_entered_at(&self, actor: &ActorId) -> f64 {
        self.player_field(actor, |state| state.entered_at, 0.0)
    }

    fn player_skin(&self, actor: &ActorId) -> String {
        self.player_field(actor, |state| state.skin.clone(), String::new())
    }

    fn player_userinfo(&self, actor: &ActorId) -> String {
        self.player_field(actor, |state| state.userinfo.clone(), String::new())
    }

    fn player_use_q2_weapons(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.use_q2_weapons, true)
    }

    fn set_spectator(&mut self, actor: &ActorId, value: bool) {
        self.set_player_field(actor, |state| state.spectator = value);
    }

    fn set_noclip(&mut self, actor: &ActorId, value: bool) {
        self.set_player_field(actor, |state| state.noclip = value);
    }

    fn set_god(&mut self, actor: &ActorId, value: bool) {
        self.set_player_field(actor, |state| state.god = value);
    }

    fn set_dead(&mut self, actor: &ActorId, value: bool) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.dead = value;
            if let Some(player) = &mut entity.player {
                player.state.dead = value;
            }
        }
    }

    fn player_respawn_time(&self, actor: &ActorId) -> f64 {
        self.player_field(actor, |state| state.respawn_time, 0.0)
    }

    fn set_respawn_time(&mut self, actor: &ActorId, value: f64) {
        self.set_player_field(actor, |state| state.respawn_time = value);
    }

    fn player_show_scores(&self, actor: &ActorId) -> bool {
        self.player_field(actor, |state| state.show_scores, false)
    }

    fn set_show_scores(&mut self, actor: &ActorId, value: bool) {
        self.set_player_field(actor, |state| state.show_scores = value);
    }

    fn set_skin(&mut self, actor: &ActorId, skin: &str) {
        self.set_player_field(actor, |state| state.skin = skin.to_string());
    }

    fn spawn_player(&mut self, actor: &ActorId) {
        self.game.player_respawn(actor);
        self.game.link(actor);
        self.game.show(actor);
    }

    fn observer(&mut self, actor: &ActorId) {
        // Observer camera/placement is engine-owned; the foundation
        // link/show keeps the body visible to spatial queries.
        self.game.show(actor);
    }

    fn teleport(
        &mut self,
        actor: &ActorId,
        origin: [f64; 3],
        angles: [f64; 3],
        velocity: [f64; 3],
    ) {
        self.game.move_body_full(
            actor,
            Q2BodyChanges {
                origin: Some(origin),
                angles: Some(angles),
                velocity: Some(velocity),
                ..Q2BodyChanges::default()
            },
            true,
        );
    }

    fn chase(&mut self, actor: &ActorId) {
        // Chase camera is engine-owned; re-show the body.
        self.game.show(actor);
    }

    fn kill_box(&mut self, actor: &ActorId) {
        // `killQ2Box` (`foundation/scenery.ts`): point trace at the box
        // origin with mask 0x2010003, 100000 damage (means 21) per
        // damageable victim until clear or a victim stays solid.
        for _ in 0..8 {
            let Some(body) = self.game.body_state(actor) else {
                return;
            };
            let (_, hit) = self.game.host().trace(&Q2TraceRequest {
                start: body.origin,
                end: body.origin,
                bounds: Some((body.bounds_min, body.bounds_max)),
                ignore: Some(actor.clone()),
                mask: 0x2010003,
                exclude: Vec::new(),
            });
            let Some((slot, _)) = hit else {
                return;
            };
            let Some(victim) = self.game.entity_by_slot(slot) else {
                return;
            };
            if victim.equals(actor) {
                return;
            }
            let throwable = self.traits.get(&victim).map(|entry| entry.1).or_else(|| {
                self.game
                    .host()
                    .combat_read(&victim)
                    .map(|state| state.can_take_damage)
            });
            if throwable == Some(false) {
                return;
            }
            let origin = self
                .game
                .body_state(actor)
                .map(|state| state.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            self.game.damage_full(
                &victim,
                actor,
                Some(actor),
                100000.0,
                0.0,
                [0.0, 0.0, 0.0],
                origin,
                [0.0, 0.0, 0.0],
                21,
                32,
                None,
            );
            match self.game.entity(&victim) {
                None => return,
                Some(entity) => {
                    if entity.solid != "none" {
                        return;
                    }
                }
            }
        }
    }

    fn link(&mut self, actor: &ActorId) {
        self.game.link(actor);
    }

    fn unlink(&mut self, actor: &ActorId) {
        if let Some(owned) = self.game.entity(actor).map(|entity| entity.actor.clone()) {
            self.game.host_mut().unlink_body(&owned);
        }
    }

    fn set_combat_traits(
        &mut self,
        actor: &ActorId,
        team: Option<&str>,
        can_take_damage: bool,
        invulnerable: bool,
    ) {
        self.traits.insert(
            actor.clone(),
            (
                team.map(|value| value.to_string()),
                can_take_damage,
                invulnerable,
            ),
        );
        let Some(owned) = self.game.entity(actor).map(|entity| entity.actor.clone()) else {
            return;
        };
        let health = self
            .game
            .entity(actor)
            .map(|entity| entity.health)
            .unwrap_or(0.0);
        let armor_kind = self.armor(actor).0;
        let powered_kind = self
            .powered_armor(actor)
            .map(|entry| entry.0)
            .unwrap_or_else(|| "none".to_string());
        let state = if let Some(mut existing) = self.game.host().combat_read(actor) {
            existing.team = team.map(|value| value.to_string());
            existing.can_take_damage = can_take_damage;
            existing.invulnerable = invulnerable;
            existing.armor_regular = armor_kind;
            existing.armor_powered = powered_kind;
            existing
        } else {
            Q2CombatState {
                health,
                armor_regular: armor_kind,
                armor_powered: powered_kind,
                mass: 0.0,
                can_take_damage,
                invulnerable,
                team: team.map(|value| value.to_string()),
            }
        };
        self.game.host_mut().combat_create(&owned, &state);
    }

    fn health(&self, actor: &ActorId) -> i32 {
        if let Some(state) = self.game.host().combat_read(actor) {
            return state.health as i32;
        }
        self.game
            .entity(actor)
            .map(|entity| entity.health as i32)
            .unwrap_or(0)
    }

    fn set_health(&mut self, actor: &ActorId, value: i32) {
        if let Some(entity) = self.game.entity_mut(actor) {
            entity.health = value as f64;
        }
        if let Some(mut state) = self.game.host().combat_read(actor) {
            state.health = value as f64;
            if let Some(owned) = self.game.entity(actor).map(|entity| entity.actor.clone()) {
                self.game.host_mut().combat_create(&owned, &state);
            }
        }
    }

    fn armor(&self, actor: &ActorId) -> (String, i32) {
        if let Some(entry) = self.armor.get(actor) {
            return (entry.0.clone(), entry.1);
        }
        if let Some(state) = self.game.host().combat_read(actor) {
            return (state.armor_regular, 0);
        }
        ("none".to_string(), 0)
    }

    fn powered_armor(&self, actor: &ActorId) -> Option<(String, i32)> {
        if let Some(entry) = self.powered.get(actor) {
            return Some((entry.0.clone(), entry.1));
        }
        if let Some(state) = self.game.host().combat_read(actor) {
            if state.armor_powered != "none" {
                return Some((state.armor_powered, 0));
            }
        }
        None
    }

    fn set_armor_points(&mut self, actor: &ActorId, value: i32) {
        let kind = self.armor(actor).0;
        self.armor.insert(actor.clone(), (kind, value));
        self.sync_combat_kind(actor);
    }

    fn set_armor_jacket(&mut self, actor: &ActorId, points: i32) {
        self.armor.insert(actor.clone(), ("q2".to_string(), points));
        self.sync_combat_kind(actor);
    }

    fn inventory_count(&self, actor: &ActorId, item: &str) -> i32 {
        self.inventory
            .get(&Self::inv_key(actor, item))
            .map(|entry| entry.0)
            .unwrap_or(0)
    }

    fn inventory_give(&mut self, actor: &ActorId, item: &str, count: i32) {
        let key = Self::inv_key(actor, item);
        let entry = self
            .inventory
            .entry(key)
            .or_insert((0, mp_item_capacity(item)));
        let capacity = entry.1.max(1);
        entry.0 = (entry.0 + count).clamp(0, capacity);
    }

    fn inventory_consume(&mut self, actor: &ActorId, item: &str, count: i32) {
        if let Some(entry) = self.inventory.get_mut(&Self::inv_key(actor, item)) {
            entry.0 = (entry.0 - count).max(0);
        }
    }

    fn inventory_configure(&mut self, actor: &ActorId, item: &str, count: i32, capacity: i32) {
        self.inventory
            .insert(Self::inv_key(actor, item), (count, capacity));
    }

    fn adjust_source_counter(&mut self, actor: &ActorId, item: &str, amount: i32) {
        let key = Self::inv_key(actor, item);
        let entry = self.inventory.entry(key).or_insert((0, 100));
        entry.0 = (entry.0 + amount).clamp(0, 100_000);
    }

    fn ammo_changed(&mut self, _actor: &ActorId, _item: &str) {}

    fn item_name(&self, classname: &str) -> Option<String> {
        self.game.item_name(classname)
    }

    fn selected_weapon(&self, actor: &ActorId) -> Option<String> {
        self.game
            .entity(actor)
            .and_then(|entity| entity.player.as_ref())
            .and_then(|player| player.state.selected_item.clone())
    }

    fn print(&mut self, text: &str, target: Option<&ActorId>, level: &str) {
        self.game.emit(&Q2PresentationEvent::Print {
            actor: target.cloned(),
            level: level.to_string(),
            text: text.to_string(),
        });
    }

    fn centerprint(&mut self, actor: &ActorId, text: &str) {
        self.game.emit(&Q2PresentationEvent::Centerprint {
            actor: actor.clone(),
            text: text.to_string(),
        });
    }

    fn entity_sound(
        &mut self,
        actor: &ActorId,
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: i32,
    ) {
        self.game
            .sound_full(actor, path, channel, volume, attenuation as f64);
    }

    fn sound_at(
        &mut self,
        actor: &ActorId,
        origin: [f64; 3],
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: i32,
        reliable: bool,
    ) {
        self.game.emit(&Q2PresentationEvent::Sound {
            actor: Some(actor.clone()),
            origin,
            path: path.to_string(),
            channel,
            volume,
            attenuation: attenuation as f64,
            reliable,
            loop_kind: "once".to_string(),
            local: false,
        });
    }

    fn entity_event(&mut self, actor: &ActorId, event: i32) {
        self.game.emit(&Q2PresentationEvent::EntityEvent {
            actor: actor.clone(),
            event,
        });
    }

    fn pickup_emit(&mut self, actor: &ActorId, item: &str, name: &str, icon: &str) {
        self.game.emit(&Q2PresentationEvent::Pickup {
            player: actor.clone(),
            item: item.to_string(),
            icon: icon.to_string(),
            name: name.to_string(),
        });
    }

    fn emit_match_status(&mut self, text: &str) {
        self.ctf_event(format!("match-status {}", text));
    }

    fn emit_menu_ctf(
        &mut self,
        actor: &ActorId,
        title: &str,
        entries: &[(String, Option<String>)],
    ) {
        self.ctf_event(format!(
            "menu-ctf {} {} {}",
            actor.slot(),
            title,
            entries.len()
        ));
    }

    fn emit_menu_lmctf(
        &mut self,
        actor: &ActorId,
        title: &str,
        entries: &[(String, Option<String>)],
    ) {
        self.ctf_event(format!(
            "menu-lmctf {} {} {}",
            actor.slot(),
            title,
            entries.len()
        ));
    }

    fn emit_hud_ctf(&mut self, actor: &ActorId, view: &CtfHudView) {
        self.ctf_event(format!(
            "hud-ctf {} team={} captures={:?} flags={:?} carried={:?} tech={:?} status={}",
            actor.slot(),
            view.team,
            view.captures,
            view.flag_states,
            view.carried,
            view.tech,
            view.status
        ));
    }

    fn emit_scoreboard_ctf(&mut self, actor: &ActorId, view: &CtfScoreboardView) {
        self.ctf_event(format!(
            "scoreboard-ctf {} red={} blue={} spectators={} captures={:?} totals={:?} layout={}",
            actor.slot(),
            view.red.len(),
            view.blue.len(),
            view.spectators.len(),
            view.captures,
            view.totals,
            view.layout
        ));
    }

    fn emit_scoreboard_lmctf(&mut self, actor: &ActorId, rows: &[MpScoreRow], layout: &str) {
        self.ctf_event(format!(
            "scoreboard-lmctf {} rows={} layout={}",
            actor.slot(),
            rows.len(),
            layout
        ));
    }

    fn emit_admin_settings(&mut self, actor: &ActorId, settings: &CtfAdminSettings) {
        self.ctf_event(format!(
            "admin-settings {} match={} setup={} start={} stay={} instant-items={} quad-drop={} instant-weapons={} lock={}",
            actor.slot(), settings.match_minutes, settings.setup_minutes, settings.start_seconds,
            settings.weapons_stay, settings.instant_items, settings.quad_drop, settings.instant_weapons,
            settings.match_lock
        ));
    }

    fn emit_score_log(
        &mut self,
        actor: &ActorId,
        victim: Option<&ActorId>,
        name: &str,
        amount: i32,
        seconds: f64,
    ) {
        self.ctf_event(format!(
            "score-log {} victim={:?} name={} amount={} seconds={}",
            actor.slot(),
            victim.map(|id| id.slot()),
            name,
            amount,
            seconds
        ));
    }

    fn emit_effect(
        &mut self,
        effect: &str,
        origin: [f64; 3],
        direction: [f64; 3],
        count: i32,
        color: i32,
    ) {
        self.game.emit(&Q2PresentationEvent::Effect {
            effect: effect.to_string(),
            origin,
            direction,
            count,
            color,
        });
    }

    fn damage(
        &mut self,
        target: &ActorId,
        attacker: Option<&ActorId>,
        inflictor: Option<&ActorId>,
        amount: f64,
        means: i32,
        flags: i32,
    ) {
        let inflictor_id = inflictor.cloned().unwrap_or_else(|| target.clone());
        let attacker_id = attacker.cloned();
        let point = self.body_origin(target);
        self.game.damage_full(
            target,
            &inflictor_id,
            attacker_id.as_ref(),
            amount,
            0.0,
            [0.0, 0.0, 0.0],
            point,
            [0.0, 0.0, 0.0],
            means,
            flags,
            None,
        );
    }

    fn damage_with_kick(
        &mut self,
        target: &ActorId,
        attacker: Option<&ActorId>,
        inflictor: Option<&ActorId>,
        amount: f64,
        knockback: f64,
        means: i32,
        flags: i32,
    ) {
        let inflictor_id = inflictor.cloned().unwrap_or_else(|| target.clone());
        let attacker_id = attacker.cloned();
        let point = self.body_origin(target);
        self.game.damage_full(
            target,
            &inflictor_id,
            attacker_id.as_ref(),
            amount,
            knockback,
            [0.0, 0.0, 0.0],
            point,
            [0.0, 0.0, 0.0],
            means,
            flags,
            None,
        );
    }

    fn radius_damage(&mut self, owner: Option<&ActorId>, amount: f64, means: i32, item: &str) {
        let _ = item;
        let Some(owner_id) = owner.cloned() else {
            return;
        };
        self.game.radius_damage(
            &owner_id,
            Some(owner_id.clone()),
            amount,
            None,
            100.0,
            means,
            0,
        );
    }

    fn radius_damage_at(
        &mut self,
        inflictor: &ActorId,
        owner: Option<&ActorId>,
        amount: f64,
        radius: f64,
        means: i32,
        item: &str,
    ) {
        let _ = item;
        self.game
            .radius_damage(inflictor, owner.cloned(), amount, None, radius, means, 0);
    }

    fn player_noise(&mut self, _owner: &ActorId, _origin: [f64; 3], _kind: &str) {}

    fn end_level(&mut self, map: Option<String>) {
        let intent = map.clone().unwrap_or_default();
        self.end_level_map = Some(map);
        self.game.host_mut().transition(&intent);
    }

    fn kick(&mut self, actor: &ActorId) {
        if !self.kicked.contains(actor) {
            self.kicked.push(actor.clone());
        }
    }

    fn diagnostic(&mut self, message: String) {
        self.game.host_mut().diagnostic(message);
    }

    fn drop_item(&mut self, player: &ActorId, item: &str, player_death: bool) -> Option<ActorId> {
        let _ = player_death;
        if self.inventory_count(player, item) <= 0 {
            return None;
        }
        self.inventory_consume(player, item, 1);
        let classname = mp_item_classname(item)
            .map(|value| value.to_string())
            .unwrap_or_else(|| item.to_string());
        let dropped = self.create(&classname);
        if let Some(model) = mp_item_model(item) {
            self.set_model(&dropped, model);
        }
        let origin = self.body_origin(player);
        self.set_origin(&dropped, origin);
        self.set_velocity(&dropped, [0.0, 0.0, 0.0]);
        self.set_solid(&dropped, "trigger");
        self.set_motion(&dropped, "toss");
        self.show(&dropped);
        Some(dropped)
    }

    fn respawn_item(&mut self, actor: &ActorId) {
        if self.game.entity(actor).is_none() {
            return;
        }
        self.set_visible(actor, true);
        self.set_solid(actor, "trigger");
        self.show(actor);
    }

    fn can_take_damage(&self, actor: &ActorId) -> bool {
        if let Some(entry) = self.traits.get(actor) {
            return entry.1;
        }
        if let Some(state) = self.game.host().combat_read(actor) {
            return state.can_take_damage;
        }
        self.game.entity(actor).is_some()
    }

    fn set_damage_pitch(&mut self, actor: &ActorId, value: f64) {
        self.set_player_field(actor, |state| state.damage_pitch = value);
    }

    fn set_damage_roll(&mut self, actor: &ActorId, value: f64) {
        self.set_player_field(actor, |state| state.damage_roll = value);
    }

    fn set_damage_time(&mut self, actor: &ActorId, value: f64) {
        self.set_player_field(actor, |state| state.damage_time = value);
    }

    fn weapon_kick(&mut self, actor: &ActorId, velocity: [f64; 3], pitch: f64) {
        let current = self.body_velocity(actor);
        let next = [
            current[0] + velocity[0],
            current[1] + velocity[1],
            current[2] + velocity[2],
        ];
        self.set_velocity(actor, next);
        self.set_damage_pitch(actor, pitch);
    }

    fn register_callbacks(&mut self) {
        // CTF (`Q2Ctf::callbacks` in `index.ts`, `register_ctf_live`).
        for name in crate::q2_ctf_runtime::CTF_THINK {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Think, &[(name, name)]);
        }
        for name in crate::q2_ctf_runtime::CTF_TOUCH {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Touch, &[(name, name)]);
        }
        for name in crate::q2_ctf_runtime::CTF_DIE {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Die, &[(name, name)]);
        }
        // LMCTF (`Q2Lmctf::callbacks`, `register_lmctf_live`).
        for name in crate::q2_lmctf_runtime::Q2Lmctf::think_callbacks() {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Think, &[(name, name)]);
        }
        for name in crate::q2_lmctf_runtime::Q2Lmctf::touch_callbacks() {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Touch, &[(name, name)]);
        }
        for name in crate::q2_lmctf_runtime::Q2Lmctf::die_callbacks() {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Die, &[(name, name)]);
        }
        // Deathball (`Q2DeathBall::callbacks`, `deathball.ts:242`,
        // `register_deathball_live`).
        for name in crate::q2_deathball::DEATHBALL_THINK {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Think, &[(name, name)]);
        }
        for name in crate::q2_deathball::DEATHBALL_TOUCH {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Touch, &[(name, name)]);
        }
        for name in crate::q2_deathball::DEATHBALL_PAIN {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Pain, &[(name, name)]);
        }
        for name in crate::q2_deathball::DEATHBALL_DIE {
            let _ = self
                .game
                .register_callbacks(CallbackFamily::Die, &[(name, name)]);
        }
    }
}
