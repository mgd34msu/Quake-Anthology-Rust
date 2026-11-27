// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF runtime kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/index.ts` (Q2Ctf source module over the
//! shared player/game services). Host inventory/trace/schema wiring stays
//! out; the spawn routing, skin, team, join, spawn-select and command
//! kernels that the live module delegates to are exact. Flags/techs route
//! to `q2_ctf`/`q2_ctf_techs` spawn parameters and register into
//! `Q2Foundation` via [`register_ctf_classnames`]. Reuses `q2_ctf` (rules/
//! flags) and `q2_ctf_match` (match plumbing).

use crate::q2_ctf::{create_q2_ctf_rules, flag_effect, flag_team, Q2CtfRules, FLAG_FRAME_BASE};
use crate::q2_ctf_match::{DM_INSTANT_ITEMS, DM_QUAD_DROP, DM_WEAPONS_STAY};
use crate::q2_ctf_techs::TECHS;
use crate::q2_runtime::{Q2Foundation, Q2Host};

/// `misc_ctf_banner` model by classname.
pub const BANNER_MODEL: &str = "models/ctf/banner/tris.md2";
pub const SMALL_BANNER_MODEL: &str = "models/ctf/banner/small.md2";
/// CTF teleporter loop sound.
pub const TELEPORT_SOUND: &str = "world/hum1.wav";
/// Teleporter destination z lift.
pub const TELEPORT_LIFT: f64 = 16.0;
/// Banner animation period.
pub const BANNER_PERIOD: i64 = 16;
/// Banner think interval.
pub const BANNER_INTERVAL: f64 = 0.1;
/// Banner frame draw.
pub fn banner_frame(frame: i64) -> i64 {
    (frame + 1).rem_euclid(BANNER_PERIOD)
}

/// Banner model for a classname.
pub fn banner_model(classname: &str) -> Option<&'static str> {
    match classname {
        "misc_ctf_banner" => Some(BANNER_MODEL),
        "misc_ctf_small_banner" => Some(SMALL_BANNER_MODEL),
        _ => None,
    }
}

/// Banner skin: spawnflag 1 picks skin 1.
pub fn banner_skin(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        1
    } else {
        0
    }
}

/// Teleporter destination origin (z lift).
pub fn teleport_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + TELEPORT_LIFT]
}

/// CTF flag models (`CTF_FLAGS` in `types.ts`).
pub const FLAG_MODEL_RED: &str = "players/male/flag1.md2";
pub const FLAG_MODEL_BLUE: &str = "players/male/flag2.md2";
/// Flag spawn render bit (`Q2CtfFlags::spawn` sets 512).
pub const FLAG_RENDER: i32 = 512;
/// Tech spawn sound (`Q2CtfTechs::register`).
pub const TECH_SOUND: &str = "items/pkup.wav";

/// Flag spawn parameters (`Q2CtfFlags::spawn`: model default, team effect,
/// render 512, frame 173, then a setup trace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtfFlagSpawn {
    pub team: i32,
    pub model: &'static str,
    pub effect: i32,
    pub render: i32,
    pub frame: i32,
}

/// Flag spawn parameters for a flag classname.
pub fn flag_spawn(classname: &str) -> Option<CtfFlagSpawn> {
    let team = flag_team(classname)?;
    Some(CtfFlagSpawn {
        team,
        model: if team == 1 {
            FLAG_MODEL_RED
        } else {
            FLAG_MODEL_BLUE
        },
        effect: flag_effect(team),
        render: FLAG_RENDER,
        frame: FLAG_FRAME_BASE,
    })
}

/// Tech spawn parameters (`Q2CtfTechs::spawn`: the tech item definition).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtfTechSpawn {
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub sound: &'static str,
}

/// Tech spawn parameters for a tech classname.
pub fn tech_spawn(classname: &str) -> Option<CtfTechSpawn> {
    for (cls, model, icon, name) in TECHS {
        if cls == classname {
            let full = match model {
                "resistance" => "models/ctf/resistance/tris.md2",
                "strength" => "models/ctf/strength/tris.md2",
                "haste" => "models/ctf/haste/tris.md2",
                "regeneration" => "models/ctf/regeneration/tris.md2",
                _ => "",
            };
            return Some(CtfTechSpawn {
                model: full,
                icon,
                name,
                sound: TECH_SOUND,
            });
        }
    }
    None
}

/// `spawn` routing decision (`Q2Ctf::spawn`: flags and techs delegate to
/// `Q2CtfFlags`/`Q2CtfTechs` before the module switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtfSpawnRoute {
    Banner,
    InfoTeleportDestination,
    TriggerTeleport,
    TeamSpawn,
    Flag,
    Tech,
    Unsupported,
}

/// Spawn routing: banners, destinations, teleporters, flags and techs are
/// handled (`item_flag_team*`/`item_tech*` are the CTF item classnames).
pub fn ctf_spawn_route(classname: &str) -> CtfSpawnRoute {
    match classname {
        "misc_ctf_banner" | "misc_ctf_small_banner" => CtfSpawnRoute::Banner,
        "info_teleport_destination" => CtfSpawnRoute::InfoTeleportDestination,
        "trigger_teleport" => CtfSpawnRoute::TriggerTeleport,
        "info_player_team1" | "info_player_team2" => CtfSpawnRoute::TeamSpawn,
        "item_flag_team1" | "item_flag_team2" => CtfSpawnRoute::Flag,
        "item_tech1" | "item_tech2" | "item_tech3" | "item_tech4" => CtfSpawnRoute::Tech,
        _ => CtfSpawnRoute::Unsupported,
    }
}

/// Every classname the CTF spawn modules register, so `Q2Foundation` admits
/// them without an "unsupported" diagnostic (`Q2CtfFlags::register`,
/// `Q2CtfTechs::register`, plus the module-switch rows).
pub const CTF_CLASSNAMES: &[&str] = &[
    "item_flag_team1",
    "item_flag_team2",
    "item_tech1",
    "item_tech2",
    "item_tech3",
    "item_tech4",
    "misc_ctf_banner",
    "misc_ctf_small_banner",
    "info_teleport_destination",
    "trigger_teleport",
    "info_player_team1",
    "info_player_team2",
];

/// Register every CTF classname into `Q2Foundation`.
pub fn register_ctf_classnames<H: Q2Host>(foundation: &mut Q2Foundation<H>) {
    for classname in CTF_CLASSNAMES {
        foundation.register_classname(classname);
    }
}

/// Trigger teleport hidden bits: invisible + serverFlags 1.
pub const TELEPORT_SERVER_FLAG: i32 = 1;

/// CTF skin rewrite: `male/ctf_r` / `male/ctf_b` (team 0 keeps the original).
pub fn ctf_skin(original: &str, team: i32) -> String {
    if team == 0 {
        original.to_string()
    } else {
        let slash = original.rfind('/');
        let model = match slash {
            Some(index) => &original[..index + 1],
            None => "male/",
        };
        format!("{}{}", model, if team == 1 { "ctf_r" } else { "ctf_b" })
    }
}

/// Admitted team: the side with fewer players wins; a tie picks randomly.
pub fn admitted_team(count1: i32, count2: i32, random: f64) -> i32 {
    if count1 < count2 {
        1
    } else if count2 < count1 {
        2
    } else if random < 0.5 {
        1
    } else {
        2
    }
}

/// Admitted fast path: deathmatchFlags 131072 and no running match join.
pub const DM_FAST_JOIN: i32 = 131072;

/// Fast-join eligibility for a common player.
pub fn fast_join(deathmatch_flags: i32, phase: &str, requested_spectator: bool) -> bool {
    (deathmatch_flags & DM_FAST_JOIN) != 0 && phase == "none" && !requested_spectator
}

/// `join` gate: match lock (pregame/game) or forced team.
pub fn join_allowed(
    match_lock: bool,
    phase: &str,
    force_join: &str,
    team: i32,
    ghost: bool,
) -> bool {
    if ghost {
        return true;
    }
    if match_lock && (phase == "pregame" || phase == "game") {
        return false;
    }
    if force_join == "red" && team != 1 {
        return false;
    }
    if force_join == "blue" && team != 2 {
        return false;
    }
    true
}

/// `teamCommand` parse: red/blue case-insensitive, else invalid.
pub fn parse_team(word: &str) -> Option<i32> {
    let lower = word.to_lowercase();
    match lower.as_str() {
        "red" => Some(1),
        "blue" => Some(2),
        _ => None,
    }
}

/// `teamCommand` messages for each state.
pub fn team_message(
    team: i32,
    phase: &str,
    word: &str,
    parsed: Option<i32>,
    same: bool,
) -> Option<String> {
    if word.is_empty() {
        return Some(format!("You are on the {} team.\n", team_name(team)));
    }
    if phase != "none" && phase != "setup" {
        return Some("Can't change teams in a match.\n".to_string());
    }
    match parsed {
        None => Some(format!("Unknown team {}.\n", word)),
        Some(_) if same => Some(format!(
            "You are already on the {} team.\n",
            team_name(team)
        )),
        Some(_) => None,
    }
}

/// `selectSpawn` candidate filter: the two nearest starts are excluded when
/// more than two starts exist.
pub fn spawn_candidates(count: usize) -> bool {
    count > 2
}

/// Filtered candidate count (indexes after removing the two nearest).
pub fn candidate_count(starts: usize) -> usize {
    if starts > 2 {
        starts - 2
    } else {
        starts
    }
}

/// `sameTeam`: both sides nonzero and equal.
pub fn same_team(first: Option<i32>, second: i32) -> bool {
    match first {
        Some(team) => team != 0 && team == second,
        None => false,
    }
}

/// `matchSetup`: setup/pregame phases stop pickups.
pub fn match_setup(phase: &str) -> bool {
    phase == "setup" || phase == "pregame"
}

/// Pickups gate (inverse of match setup).
pub fn pickups_allowed(phase: &str) -> bool {
    !match_setup(phase)
}

/// Respawn due: match-scheduled first, else the player respawn time.
pub fn respawn_due(match_at: Option<f64>, player_time: f64, now: f64) -> bool {
    match match_at {
        Some(at) => at <= now,
        None => player_time < now,
    }
}

/// `weaponInput` merge: CTF haste and instant-weapons OR into the base input.
pub fn weapon_input(
    haste: bool,
    tech_haste: bool,
    instant: bool,
    instant_weapons: bool,
) -> (bool, bool) {
    (haste || tech_haste, instant || instant_weapons)
}

/// Grapple re-give gate: native grapple, teamed, alive, ungrappled.
pub fn grapple_regive(
    native_enabled: bool,
    team: i32,
    use_weapons: bool,
    dead: bool,
    count: i32,
) -> bool {
    native_enabled && team != 0 && use_weapons && !dead && count == 0
}

/// Observer flag set.
pub const OBSERVER_SERVER_FLAG: i32 = 1;
/// Team-switch kill: 100000 damage, MOD 23, flags 32.
pub const TEAM_SWITCH_DAMAGE: f64 = 100000.0;
pub const TEAM_SWITCH_MOD: i32 = 23;
pub const TEAM_SWITCH_FLAGS: i32 = 32;

/// `ctf-settings` boolean spellings.
pub fn settings_bool(value: &str) -> Option<bool> {
    match value {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// `ctf-settings` number validation: non-empty, finite, positive.
pub fn settings_number(value: &str) -> Option<f64> {
    if value.trim().is_empty() {
        return None;
    }
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() && number > 0.0 => Some(number),
        _ => None,
    }
}

/// `ctf-settings` key names.
pub const SETTINGS_NUMERIC: [&str; 3] = ["matchMinutes", "setupMinutes", "startSeconds"];
pub const SETTINGS_BOOLEAN: [&str; 5] = [
    "weaponsStay",
    "instantItems",
    "quadDrop",
    "instantWeapons",
    "matchLock",
];

/// Admin DM flags for weaponsStay/instantItems/quadDrop.
pub fn admin_dm_flags(
    current: i32,
    weapons_stay: bool,
    instant_items: bool,
    quad_drop: bool,
) -> i32 {
    let mut flags = current;
    if weapons_stay {
        flags |= DM_WEAPONS_STAY;
    } else {
        flags &= !DM_WEAPONS_STAY;
    }
    if instant_items {
        flags |= DM_INSTANT_ITEMS;
    } else {
        flags &= !DM_INSTANT_ITEMS;
    }
    if quad_drop {
        flags |= DM_QUAD_DROP;
    } else {
        flags &= !DM_QUAD_DROP;
    }
    flags
}

/// Playerlist line width cap.
pub const PLAYERLIST_CAP: usize = 1399;

/// `menuAction` validity for team-less players (join/chase/match).
pub fn menu_opens_for(action: &str, team: i32) -> bool {
    match action {
        "join-red" | "join-blue" | "chase" | "match" => team == 0,
        _ => true,
    }
}

/// Match menu gate: competition required and no running match.
pub fn match_menu_allowed(competition: i32, phase: &str) -> bool {
    competition != 0 && phase == "none"
}

/// Default rules re-export (q2_ctf::create_q2_ctf_rules).
pub fn default_rules() -> Q2CtfRules {
    create_q2_ctf_rules()
}

/// Team display name for command messages.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}

// ---------------------------------------------------------------------------
// Live layer (`Q2Ctf` in `index.ts`): the source-module orchestrator over
// `Q2CtfFlags` / `Q2CtfMatch` / `Q2CtfTechs` plus the presentation class,
// driven through the shared [`Q2MpHost`] seam, including think/touch
// dispatch, the damage/source-rules forwarders and checkpoint
// capture/restore. Grapple state is owned by the grapple layer; the
// grapple touches below (equipment bind, reset, regive) are documented
// no-ops pending that worker's wiring.
// ---------------------------------------------------------------------------

use crate::q2_callbacks::CallbackFamily;
use crate::q2_ctf::{
    capture_ctf_state, carried_ctf_flag, ctf_can_see, restore_ctf_state, MatchPhase, Q2CtfFlags,
    Q2CtfPlayerState,
};
use crate::q2_ctf_checkpoint::{Q2CtfCheckpoint, SavedActor, RESTORE_ERROR};
use crate::q2_ctf_match::Q2CtfMatch;
use crate::q2_ctf_presentation::{blink_bit, blink_team, id_beats, location_in_range};
use crate::q2_ctf_techs::{
    capped_ping, layout_fits, row_cmp, tech_name, Q2CtfTechs, LOCATION_PRIORITIES,
};
use crate::q2_grapple_hooks::{restore_ctf_grapple, CtfGrappleState, SavedCtfGrapple};
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_mp_ctf::{
    vadd, vlen, vscale, vsub, CtfAdminSettings, CtfHudView, CtfScoreboardView, MpScoreRow, Q2MpHost,
};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Live think names (`Q2Ctf` `callbacks.think` in `index.ts`: flag 3 +
/// tech 2 + banner 1). The grapple equipment defines no think.
pub const CTF_THINK: [&str; 6] = [
    "CTFFlagThink",
    "CTFFlagSetup",
    "CTFDropFlagThink",
    "TechThink",
    "SpawnTechs",
    "misc_ctf_banner_think",
];
/// Live touch names (`callbacks.touch` minus the grapple-equipment
/// `CTFGrappleTouch`, which the grapple layer owns).
pub const CTF_TOUCH: [&str; 3] = ["CTFDropFlagTouch", "CTF_FlagTouch", "old_teleporter_touch"];
/// Live die names (`callbacks.die`): the grapple crush reset, executed
/// by the grapple layer. `use`/`pain`/`blocked` are empty in TS, so
/// only think/touch/die have names to register.
pub const CTF_DIE: [&str; 1] = ["grapple_die"];

/// `Q2Ctf` source-module orchestrator (`index.ts`). Rules live on the
/// owned `Q2CtfMatch` (single source; see `rules()`).
pub struct Q2Ctf {
    pub states: HashMap<ActorId, Q2CtfPlayerState>,
    pub match_: Q2CtfMatch,
    /// Native grapple enabled (`ctf/g_ctf.c:3379`: always active in Q2 CTF starting inventory).
    pub native_grapple: bool,
    /// Owned CTF grapple equipment state (`Q2CtfGrappleEquipment`).
    pub grapple: crate::q2_ctf_grapple::Q2CtfGrappleEquipment,
}

impl Q2Ctf {
    pub fn new(rules: Q2CtfRules) -> Self {
        Self {
            states: HashMap::new(),
            match_: Q2CtfMatch::new(rules),
            native_grapple: true,
            grapple: crate::q2_ctf_grapple::Q2CtfGrappleEquipment::new(),
        }
    }

    /// Reset a player's grapple hook (`CTFPlayerResetGrapple`).
    pub fn reset_grapple(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let key = (actor.slot() as i32, actor.generation() as i32);
        if let Some(hook_key) = self.grapple.get_state(key).and_then(|s| s.grapple) {
            for ent in host.find_classname("weapon_grapple") {
                if (ent.slot() as i32, ent.generation() as i32) == hook_key {
                    host.remove(&ent);
                }
            }
        }
        let _ = self.grapple.reset(key, false, host.now());
    }

    /// Owned rules (single source on the match).
    pub fn rules(&self) -> &Q2CtfRules {
        &self.match_.rules
    }

    /// Weapon source-rules kind (`setSourceRules({ kind: "ctf", ... })`).
    pub const SOURCE_KIND: &'static str = "ctf";

    /// `itemName`: shared item-module display name.
    pub fn item_name(&self, host: &impl Q2MpHost, classname: &str) -> Option<String> {
        host.item_name(classname)
    }

    pub fn think_callbacks() -> [&'static str; 6] {
        CTF_THINK
    }
    pub fn touch_callbacks() -> [&'static str; 3] {
        CTF_TOUCH
    }
    /// Die names (`callbacks.die`): the grapple crush reset, executed by
    /// the grapple layer.
    pub fn die_callbacks() -> [&'static str; 1] {
        CTF_DIE
    }
    /// `use` names (`callbacks.use`): empty in TS (no flag/tech/grapple
    /// `use` callbacks). See [`register_ctf_live`].
    pub fn use_callbacks() -> [&'static str; 0] {
        []
    }
    /// `pain` names (`callbacks.pain`): empty in TS.
    pub fn pain_callbacks() -> [&'static str; 0] {
        []
    }
    /// `blocked` names (`callbacks.blocked`): empty in TS.
    pub fn blocked_callbacks() -> [&'static str; 0] {
        []
    }

    /// `spawn`: flag/tech routing, banners, teleporter destinations.
    pub fn spawn(&self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        if Q2CtfFlags::spawn(host, actor) || Q2CtfTechs::spawn(host, actor) {
            return true;
        }
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        match snapshot.classname.as_str() {
            "info_player_team1" | "info_player_team2" => true,
            "misc_ctf_banner" | "misc_ctf_small_banner" => {
                let model = banner_model(&snapshot.classname).unwrap_or("");
                let random_frame = host.random();
                host.set_model(actor, model);
                host.set_entity_skin(actor, banner_skin(snapshot.spawnflags));
                host.set_frame(actor, (random_frame * 16.0).floor() as i32);
                host.set_solid(actor, "none");
                host.set_motion(actor, "stationary");
                host.show(actor);
                host.schedule(actor, BANNER_INTERVAL, "misc_ctf_banner_think");
                true
            }
            "info_teleport_destination" => {
                host.set_origin(actor, teleport_origin(snapshot.origin));
                true
            }
            "trigger_teleport" => {
                if snapshot.target.is_empty() {
                    host.diagnostic("teleporter without a target".to_string());
                    host.remove(actor);
                    return true;
                }
                host.set_visible(actor, false);
                host.set_server_flags(actor, snapshot.server_flags | TELEPORT_SERVER_FLAG);
                host.set_touch(actor, Some("old_teleporter_touch"));
                if snapshot.model.starts_with('*') {
                    if let Some(bounds) = snapshot.model[1..]
                        .parse::<i32>()
                        .ok()
                        .and_then(|model| host.inline_model_bounds(model))
                    {
                        host.set_origin(actor, bounds.0);
                    }
                }
                host.set_solid(actor, "trigger");
                host.show(actor);
                let sound = host.create("ctf_teleport_sound");
                host.set_enemy(actor, Some(&sound));
                let origin = vscale(vadd(snapshot.bounds_min, snapshot.bounds_max), 0.5);
                host.set_origin(&sound, origin);
                host.entity_sound(&sound, TELEPORT_SOUND, 0, 1.0, 1);
                true
            }
            _ => false,
        }
    }

    /// `misc_ctf_banner_think`: 16-frame banner cycle.
    pub fn banner_think(host: &mut impl Q2MpHost, actor: &ActorId) {
        if let Some(snapshot) = host.entity(actor) {
            host.set_frame(actor, banner_frame(snapshot.frame as i64) as i32);
        }
        host.show(actor);
        host.schedule(actor, BANNER_INTERVAL, "misc_ctf_banner_think");
    }

    /// `old_teleporter_touch` (`ctf/g_ctf.c:3365-3416`): zero velocity, set
    /// `pm_time = 20` (`160 >> 3`) + `PMF_TIME_TELEPORT`, and reset grapple.
    pub fn teleport_touch(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, other: &ActorId) {
        if host.entity(other).is_none() || !host.is_player(other) {
            return;
        }
        self.reset_grapple(host, other);
        let target = host.entity(actor).map(|s| s.target).unwrap_or_default();
        let Some(destination) = host.find_targetname(&target).into_iter().next() else {
            host.diagnostic("Couldn't find CTF teleporter destination".to_string());
            return;
        };
        let body = host.entity(&destination).unwrap_or_default();
        let velocity = [0.0, 0.0, 0.0];
        host.unlink(other);
        host.set_origin(other, body.origin);
        host.set_velocity(other, velocity);
        host.set_pm_time(
            other,
            crate::q2_ctf::CTF_TELEPORT_PM_TIME,
            crate::q2_ctf::PMF_TIME_TELEPORT,
        );
        host.set_angles(other, [0.0, body.angles[1], 0.0]);
        host.teleport(other, body.origin, body.angles, velocity);
        if let Some(snapshot) = host.entity(actor) {
            if let Some(enemy) = snapshot_teleport_enemy(&snapshot) {
                host.entity_event(&enemy, 6);
            }
        }
        host.entity_event(other, 6);
        host.kill_box(other);
        host.link(other);
    }

    /// Think dispatch (`callbacks.think`): flag/tech/banner thinks by name.
    /// Unknown names return `false`.
    pub fn think(&mut self, host: &mut impl Q2MpHost, name: &str, actor: &ActorId) -> bool {
        match name {
            "CTFFlagThink" => Q2CtfFlags::animate_think(host, actor),
            "CTFFlagSetup" => Q2CtfFlags::setup_think(host, actor),
            "CTFDropFlagThink" => Q2CtfFlags::dropped_think(host, actor),
            "TechThink" => Q2CtfTechs::think(host, actor),
            "SpawnTechs" => Q2CtfTechs::spawn_techs(host, actor),
            "misc_ctf_banner_think" => Self::banner_think(host, actor),
            _ => return false,
        }
        true
    }

    /// Touch dispatch (`callbacks.touch`): flag touches + teleporter.
    /// `CTFGrappleTouch` is grapple-owned and returns `false` here.
    pub fn touch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> bool {
        match name {
            "CTF_FlagTouch" => Q2CtfFlags::touch(
                host,
                &mut self.states,
                &mut self.match_.state,
                actor,
                other,
                false,
            ),
            "CTFDropFlagTouch" => Q2CtfFlags::touch(
                host,
                &mut self.states,
                &mut self.match_.state,
                actor,
                other,
                true,
            ),
            "old_teleporter_touch" => self.teleport_touch(host, actor, other),
            _ => return false,
        }
        true
    }

    /// Register the CTF callbacks (TS `callbacks` getter via
    /// `game.sourceCallbacks.register(this.callbacks)`). Mirrors
    /// `DeathballLive::register` / [`register_ctf_live`]: the host
    /// calls this at construction / spawn — `Q2MpHost` has no
    /// `register_callbacks` seam. The grapple-equipment
    /// `CTFGrappleTouch` touch is equipment-owned and not registered
    /// here (the grapple layer registers it with its equipment
    /// callbacks).
    pub fn register(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        register_ctf_live(registry)
    }

    /// Die dispatch (`callbacks.die`): routes `grapple_die` to grapple reset.
    pub fn die_dispatch(&mut self, host: &mut impl Q2MpHost, name: &str, actor: &ActorId) -> bool {
        if name == "grapple_die" {
            self.death(host, actor);
            return true;
        }
        false
    }

    /// `afterSpawn`: match phase + tech wave.
    pub fn after_spawn(&mut self, host: &mut impl Q2MpHost) {
        self.match_.after_spawn(host.now());
        Q2CtfTechs::setup(host);
    }

    /// `admitted`: fast-join or observer + join menu.
    pub fn admitted(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        if self.states.contains_key(actor) {
            return;
        }
        self.states
            .insert(actor.clone(), Q2CtfPlayerState::default());
        let phase = self.match_.state.phase.as_str();
        if fast_join(
            host.deathmatch_flags(),
            phase,
            host.player_requested_spectator(actor),
        ) {
            let (mut one, mut two) = (0, 0);
            for member in self.states.values() {
                if member.team == 1 {
                    one += 1;
                } else if member.team == 2 {
                    two += 1;
                }
            }
            let team = admitted_team(one, two, host.random());
            if let Some(state) = self.states.get_mut(actor) {
                state.team = team;
            }
            self.assign_skin(host, actor);
            self.spawn_player(host, actor);
            return;
        }
        self.set_observer(host, actor);
        self.join_menu(host, actor);
    }

    /// `assignSkin`: `male/ctf_r|ctf_b` (team 0 keeps the original).
    pub fn assign_skin(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        let original = userinfo_get(&host.player_userinfo(actor), "skin")
            .unwrap_or_else(|| host.player_skin(actor));
        let skin = ctf_skin(&original, team);
        host.set_skin(actor, &skin);
    }

    /// `spawnPlayer`: live body for a teamed player.
    pub fn spawn_player(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        host.set_spectator(actor, false);
        host.set_noclip(actor, false);
        host.set_dead(actor, false);
        host.set_god(actor, false);
        if let Some(snapshot) = host.entity(actor) {
            host.set_server_flags(actor, snapshot.server_flags & !TELEPORT_SERVER_FLAG);
            host.set_visible(actor, true);
        }
        host.spawn_player(actor);
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        host.set_combat_traits(actor, Some(team_name(team)), true, false);
        if self.native_grapple && host.player_use_q2_weapons(actor) {
            host.inventory_configure(actor, "q2:weapon_grapple", 1, 1);
        }
        self.assign_skin(host, actor);
    }

    /// `join`: team assignment with the match-lock/force gates.
    pub fn join(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
        team: i32,
        ghost: bool,
    ) -> bool {
        let phase = self.match_.state.phase;
        let phase_str = phase.as_str();
        let allowed = join_allowed(
            self.match_.rules.match_lock,
            phase_str,
            &self.match_.rules.force_join.clone(),
            team,
            ghost,
        );
        if !allowed {
            return false;
        }
        self.drop_inventory(host, actor);
        let name = host.player_name(actor);
        match self.states.get_mut(actor) {
            Some(state) => {
                state.team = team;
                state.spawn_state = 0;
                state.ready = false;
            }
            None => return false,
        }
        if phase == MatchPhase::Game && !ghost {
            let code = self.states.get(actor).and_then(|s| s.ghost_code);
            let (slot, generation) = (actor.slot() as i32, actor.generation() as i32);
            if let Some(message) = self.match_.assign_ghost(
                team,
                &name,
                (slot, generation),
                host.random(),
                host.max_clients(),
                code,
            ) {
                // The source prints the code (chat) then the rejoin hint (high);
                // the kernel keeps them as one string, so print it high.
                host.print(&message, Some(actor), "high");
            }
        }
        self.spawn_player(host, actor);
        host.entity_event(actor, 6);
        host.print(
            &format!("{} joined the {} team.\n", name, team_name(team)),
            None,
            "high",
        );
        if phase == MatchPhase::Setup {
            host.centerprint(actor, "Type \"ready\" in console to ready up.");
        }
        true
    }

    /// `teamCommand`: red/blue selection with the kill-on-switch path.
    pub fn team_command(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, word: &str) {
        let state_team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        if word.is_empty() {
            host.print(
                &format!("You are on the {} team.\n", team_name(state_team)),
                Some(actor),
                "high",
            );
            return;
        }
        let phase = self.match_.state.phase.as_str();
        if phase != "none" && phase != "setup" {
            host.print("Can't change teams in a match.\n", Some(actor), "high");
            return;
        }
        let Some(team) = parse_team(word) else {
            host.print(&format!("Unknown team {}.\n", word), Some(actor), "high");
            return;
        };
        if state_team == team {
            host.print(
                &format!("You are already on the {} team.\n", team_name(team)),
                Some(actor),
                "high",
            );
            return;
        }
        let previous = state_team;
        self.drop_inventory(host, actor);
        if previous != 0 {
            host.set_god(actor, false);
            host.set_combat_traits(actor, Some(team_name(previous)), true, false);
            host.damage(
                actor,
                Some(actor),
                Some(actor),
                TEAM_SWITCH_DAMAGE,
                TEAM_SWITCH_MOD,
                TEAM_SWITCH_FLAGS,
            );
            host.set_score(actor, 0);
        }
        self.join(host, actor, team, false);
    }

    fn set_observer(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        host.set_spectator(actor, true);
        host.set_noclip(actor, true);
        host.set_god(actor, false);
        host.set_combat_traits(actor, None, false, false);
        if let Some(snapshot) = host.entity(actor) {
            host.set_visible(actor, false);
            host.set_server_flags(actor, snapshot.server_flags | OBSERVER_SERVER_FLAG);
        }
        host.set_solid(actor, "none");
        host.show(actor);
        host.observer(actor);
    }

    /// `observer`: leave the team, park as observer, re-open the menu.
    pub fn observer(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        self.drop_inventory(host, actor);
        if let Some(state) = self.states.get_mut(actor) {
            state.team = 0;
            state.ready = false;
            state.match_respawn_at = None;
        }
        host.set_score(actor, 0);
        self.set_observer(host, actor);
        self.assign_skin(host, actor);
        self.join_menu(host, actor);
    }

    /// Farthest/nearest spawn scan glue for `select_spawn` (`PlayersRangeFromSpot`,
    /// `ctf/p_client.c:835-975`: skips dead players `health <= 0` and spectators).
    fn player_range(host: &impl Q2MpHost, spot_origin: [f64; 3]) -> f64 {
        let mut best = f64::MAX;
        for player in host.players() {
            if host.health(&player) <= 0 || host.player_spectator(&player) {
                continue;
            }
            if let Some(body) = host.entity(&player) {
                best = best.min(vlen(vsub(body.origin, spot_origin)));
            }
        }
        if best == f64::MAX {
            0.0
        } else {
            best
        }
    }

    /// `selectSpawn`: team spawns first, deathmatch fallback.
    pub fn select_spawn(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
    ) -> Option<([f64; 3], [f64; 3])> {
        let team = self.states.get(actor)?.team;
        if team == 0 {
            return None;
        }
        let mut spot: Option<ActorId> = None;
        if self.states.get(actor).map(|s| s.spawn_state) == Some(0) {
            if let Some(state) = self.states.get_mut(actor) {
                state.spawn_state += 1;
            }
            let starts = host.find_classname(&format!("info_player_team{}", team));
            if !starts.is_empty() {
                let mut ranked: Vec<(ActorId, f64)> = starts
                    .iter()
                    .map(|id| {
                        (
                            id.clone(),
                            host.entity(id)
                                .map(|s| Self::player_range(host, s.origin))
                                .unwrap_or(0.0),
                        )
                    })
                    .collect();
                ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
                let mut candidates = starts.clone();
                if starts.len() > 2 && ranked.len() >= 2 {
                    candidates.retain(|id| *id != ranked[0].0 && *id != ranked[1].0);
                }
                let index = (host.random() * candidates.len() as f64).floor() as usize;
                spot = candidates.get(index).cloned();
            }
        }
        if spot.is_none() {
            let deaths = host.find_classname("info_player_deathmatch");
            if !deaths.is_empty() {
                if (host.deathmatch_flags() & 512) != 0 {
                    // `DF_SPAWN_FARTHEST` (512): pick the single farthest DM spot.
                    let mut ranked: Vec<(ActorId, f64)> = deaths
                        .iter()
                        .map(|id| {
                            (
                                id.clone(),
                                host.entity(id)
                                    .map(|s| Self::player_range(host, s.origin))
                                    .unwrap_or(0.0),
                            )
                        })
                        .collect();
                    ranked
                        .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                    spot = ranked.into_iter().next().map(|(id, _)| id);
                } else {
                    // `SelectRandomDeathmatchSpawnPoint`: random excluding the 2 closest spots.
                    let mut ranked: Vec<(ActorId, f64)> = deaths
                        .iter()
                        .map(|id| {
                            (
                                id.clone(),
                                host.entity(id)
                                    .map(|s| Self::player_range(host, s.origin))
                                    .unwrap_or(0.0),
                            )
                        })
                        .collect();
                    ranked
                        .sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
                    let mut candidates = deaths.clone();
                    if deaths.len() > 2 && ranked.len() >= 2 {
                        candidates.retain(|id| *id != ranked[0].0 && *id != ranked[1].0);
                    }
                    let index = (host.random() * candidates.len() as f64).floor() as usize;
                    spot = candidates.get(index).cloned();
                }
            }
        }
        spot.and_then(|id| host.entity(&id))
            .map(|body| (body.origin, body.angles))
    }

    /// `MOD_TELEFRAG` ordinal (`ctf/g_local.h:496`).
    pub const MOD_TELEFRAG: i32 = 21;

    /// `score` with `means_of_death` (`ctf/p_client.c:521-527`): if a player with
    /// `spawn_state < 2` is telefragged (`MOD_TELEFRAG`) by a teammate at start,
    /// deduct 1 from attacker score and reset `victim.spawn_state = 0`.
    pub fn score_with_means(
        &mut self,
        host: &mut impl Q2MpHost,
        victim: &ActorId,
        attacker: Option<&ActorId>,
        change: i32,
        recipient: &ActorId,
        means_of_death: i32,
    ) {
        if means_of_death == Self::MOD_TELEFRAG {
            if let Some(att) = attacker {
                let victim_team = self.states.get(victim).map(|s| s.team).unwrap_or(0);
                let victim_spawn = self.states.get(victim).map(|s| s.spawn_state).unwrap_or(2);
                let attacker_team = self.states.get(att).map(|s| s.team).unwrap_or(0);
                if victim_spawn < 2 && victim_team != 0 && victim_team == attacker_team {
                    host.add_score(att, -1);
                    if let Some(v_state) = self.states.get_mut(victim) {
                        v_state.spawn_state = 0;
                    }
                    return;
                }
            }
        }
        host.add_score(recipient, change);
        Q2CtfFlags::frag(
            host,
            &mut self.states,
            &mut self.match_.state,
            victim,
            attacker,
        );
    }

    /// `score`: shared score add + flag frag bonuses.
    pub fn score(
        &mut self,
        host: &mut impl Q2MpHost,
        victim: &ActorId,
        attacker: Option<&ActorId>,
        change: i32,
        recipient: &ActorId,
    ) {
        self.score_with_means(host, victim, attacker, change, recipient, 0);
    }

    /// `hurtCarrier` (damage `afterHealth`): stamp the carrier's attacker.
    pub fn hurt_carrier(
        &mut self,
        host: &mut impl Q2MpHost,
        target: &ActorId,
        attacker: Option<&ActorId>,
    ) {
        Q2CtfFlags::hurt_carrier(host, &mut self.states, target, attacker);
    }

    /// `sameTeam`: both sides nonzero and equal.
    pub fn same_team(&self, one: Option<&ActorId>, two: &ActorId) -> bool {
        same_team(
            one.and_then(|id| self.states.get(id).map(|s| s.team)),
            self.states.get(two).map(|s| s.team).unwrap_or(0),
        )
    }

    /// `dropInventory`: flag + tech drops + grapple reset.
    pub fn drop_inventory(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        self.reset_grapple(host, actor);
        Q2CtfFlags::drop(host, actor);
        Q2CtfTechs::drop(host, actor, true);
    }

    /// `death`: reset grapple hook on player death (`ctf/p_client.c:533`).
    pub fn death(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        self.reset_grapple(host, actor);
    }

    /// `disconnect`: ghost sync, drops, election/ghost cleanup.
    pub fn disconnect(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let ghost_code = self.states.get(actor).and_then(|s| s.ghost_code);
        let (score, name) = (host.player_score(actor), host.player_name(actor));
        self.match_.sync_ghost(ghost_code, score, &name);
        self.drop_inventory(host, actor);
        if let Some(code) = ghost_code {
            if let Some(ghost) = self.match_.state.ghosts.iter_mut().find(|g| g.code == code) {
                ghost.actor = None;
            }
        }
        if self
            .match_
            .state
            .election
            .as_ref()
            .map(|e| e.target == (actor.slot() as i32, actor.generation() as i32))
            .unwrap_or(false)
        {
            self.match_.state.election = None;
        }
        self.states.remove(actor);
    }

    /// `beforePlayer`: match respawns.
    pub fn before_player(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let Some(state) = self.states.get(actor).cloned() else {
            return;
        };
        if let Some(at) = state.match_respawn_at {
            if at <= host.now() {
                if let Some(state) = self.states.get_mut(actor) {
                    state.match_respawn_at = None;
                }
                self.spawn_player(host, actor);
            }
            return;
        }
        let phase = self.match_.state.phase;
        let dead = host.player_dead(actor);
        let respawn = host.player_respawn_time(actor);
        if state.team != 0 && phase == MatchPhase::Game && dead && respawn < host.now() {
            self.spawn_player(host, actor);
        }
    }

    /// `weaponInput`: tech haste + instant-weapons merge.
    pub fn weapon_input(
        &self,
        host: &impl Q2MpHost,
        actor: &ActorId,
        haste: bool,
        instant: bool,
    ) -> (bool, bool) {
        let tech_haste = Q2CtfTechs::haste(host, &self.states, actor);
        weapon_input(
            haste,
            tech_haste,
            instant,
            self.match_.rules.instant_weapons,
        )
    }

    /// `strength` (damage `beforeMomentum`): doubled outgoing damage.
    pub fn strength(&self, host: &impl Q2MpHost, actor: Option<&ActorId>, damage: i32) -> i32 {
        match actor {
            Some(actor) => Q2CtfTechs::strength(host, &self.states, actor, damage),
            None => damage,
        }
    }

    /// `resistance` (damage `afterArmor`): halved incoming damage + hum.
    pub fn resistance(&self, host: &mut impl Q2MpHost, actor: &ActorId, take: i32) -> i32 {
        Q2CtfTechs::resistance(host, &self.states, actor, take)
    }

    /// Source-rules `haste` query (Time Accel ownership).
    pub fn haste(&self, host: &impl Q2MpHost, actor: &ActorId) -> bool {
        Q2CtfTechs::haste(host, &self.states, actor)
    }

    /// Source-rules `strengthSound`: throttled Power Amplifier hum.
    pub fn strength_sound(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        Q2CtfTechs::strength_sound(host, &mut self.states, actor)
    }

    /// Source-rules `hasteSound`: throttled Time Accel hum.
    pub fn haste_sound(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        Q2CtfTechs::haste_sound(host, &mut self.states, actor);
    }

    /// `hasRegeneration` ownership (AutoDoc).
    pub fn has_regeneration(&self, host: &impl Q2MpHost, actor: &ActorId) -> bool {
        Q2CtfTechs::has_regeneration(host, &self.states, actor)
    }

    /// Tech item `pickup`: phase gate + one-tech rule (item-module closure).
    pub fn tech_pickup(
        &mut self,
        host: &mut impl Q2MpHost,
        tech: &ActorId,
        player: &ActorId,
    ) -> bool {
        Q2CtfTechs::pickup(host, &mut self.states, &self.match_.state, tech, player)
    }

    /// `afterPlayer`: grapple regive + tech regen + flag effects + HUD.
    pub fn after_player(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        if !self.states.contains_key(actor) {
            return;
        }
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        if grapple_regive(
            self.native_grapple,
            team,
            host.player_use_q2_weapons(actor),
            host.player_dead(actor),
            host.inventory_count(actor, "q2:weapon_grapple"),
        ) {
            host.inventory_configure(actor, "q2:weapon_grapple", 1, 1);
        }
        Q2CtfTechs::regenerate(host, &mut self.states, actor);
        Q2CtfFlags::effects(host, actor);
        let (score, name) = (host.player_score(actor), host.player_name(actor));
        let code = self.states.get(actor).and_then(|s| s.ghost_code);
        self.match_.sync_ghost(code, score, &name);
        self.hud(host, actor);
    }

    /// `afterPlayerFrames`: ghost cross-sync.
    pub fn after_player_frames(&mut self, host: &mut impl Q2MpHost) {
        for actor in host.players() {
            let (score, name) = (host.player_score(&actor), host.player_name(&actor));
            let code = self.states.get(&actor).and_then(|s| s.ghost_code);
            self.match_.sync_ghost(code, score, &name);
        }
    }

    /// `checkRules`: phase clocks → start/end/end-level + status emit.
    pub fn check_rules(&mut self, host: &mut impl Q2MpHost) -> bool {
        let waiting = host
            .players()
            .iter()
            .filter(|actor| {
                self.states
                    .get(*actor)
                    .map(|s| s.team != 0 && !s.ready)
                    .unwrap_or(false)
            })
            .count();
        let outcome = self.match_.check_rules(host.now(), waiting);
        if outcome.capture_limit {
            host.print("Capturelimit hit.\n", None, "high");
            return true;
        }
        if outcome.reset_players {
            self.reset_players(host);
        }
        if outcome.started {
            self.start(host);
        }
        if outcome.ended {
            self.end(host);
        }
        if let Some(status) = outcome.status {
            host.emit_match_status(&status);
        }
        false
    }

    /// `matchSetup` / `pickupsAllowed` gates.
    pub fn match_setup(&self) -> bool {
        match_setup(self.match_.state.phase.as_str())
    }
    pub fn pickups_allowed(&self) -> bool {
        pickups_allowed(self.match_.state.phase.as_str())
    }

    /// `resetPlayers`: park everyone as observer, reset techs/flags.
    /// (Timed-out item respawns are host-owned `q2_items_respawn` thinks.)
    pub fn reset_players(&mut self, host: &mut impl Q2MpHost) {
        for actor in host.players() {
            if self.states.contains_key(&actor) {
                self.observer(host, &actor);
            }
        }
        Q2CtfTechs::reset(host);
        Q2CtfFlags::reset_all(host);
    }

    /// `start`: open the game phase with staggered respawns.
    pub fn start(&mut self, host: &mut impl Q2MpHost) {
        let players: Vec<(ActorId, i32)> = host
            .players()
            .into_iter()
            .filter_map(|actor| self.states.get(&actor).map(|s| (actor, s.team)))
            .collect();
        let teams: Vec<(i32, bool)> = players.iter().map(|(_, team)| (*team, true)).collect();
        let randoms: Vec<f64> = players.iter().map(|_| host.random()).collect();
        let now = host.now();
        let respawns = self.match_.start(&teams, &randoms, now);
        for ((actor, _), at) in players.into_iter().zip(respawns) {
            host.set_score(&actor, 0);
            if let Some(state) = self.states.get_mut(&actor) {
                state.spawn_state = 0;
                state.ghost_code = None;
                state.last_returned_flag = None;
                state.last_fragged_carrier = None;
                state.last_hurt_carrier = None;
            }
            host.centerprint(
                &actor,
                "******************\n\nMATCH HAS STARTED!\n\n******************",
            );
            if self.states.get(&actor).map(|s| s.team) == Some(0) {
                continue;
            }
            let name = host.player_name(&actor);
            let team = self.states.get(&actor).map(|s| s.team).unwrap_or(0);
            let (slot, generation) = (actor.slot() as i32, actor.generation() as i32);
            if let Some(message) = self.match_.assign_ghost(
                team,
                &name,
                (slot, generation),
                host.random(),
                host.max_clients(),
                None,
            ) {
                host.print(&message, Some(&actor), "high");
            }
            host.observer(&actor);
            host.set_dead(&actor, true);
            host.set_god(&actor, false);
            if host.entity(&actor).is_some() {
                host.set_visible(&actor, false);
            }
            host.show(&actor);
            if let Some(state) = self.states.get_mut(&actor) {
                state.match_respawn_at = Some(at);
            }
            host.set_respawn_time(&actor, at);
        }
    }

    /// `end`: winner lines + end level.
    pub fn end(&mut self, host: &mut impl Q2MpHost) {
        let totals = {
            let pairs: Vec<(i32, i32)> = host
                .players()
                .into_iter()
                .filter_map(|actor| {
                    let team = self.states.get(&actor).map(|s| s.team)?;
                    Some((team, host.player_score(&actor)))
                })
                .collect();
            Q2CtfMatch::totals(&pairs)
        };
        let (team1, team2, total1, total2) = (
            self.match_.state.team1,
            self.match_.state.team2,
            totals.0,
            totals.1,
        );
        let (_captures, _points, winner) = self.match_.end(totals);
        host.print(
            &format!(
                "MATCH COMPLETED!\nRED TEAM: {} captures, {} points\nBLUE TEAM: {} captures, {} points\n",
                team1, total1, team2, total2
            ),
            None,
            "chat",
        );
        host.print(&winner, None, "chat");
        host.end_level(None);
    }

    /// `menuAction` / `command` command dispatcher.
    pub fn command(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &ActorId,
        command: &str,
        args: &[&str],
    ) -> bool {
        if matches!(command, "hook" | "+hook" | "unhook" | "-hook") {
            let key = (actor.slot() as i32, actor.generation() as i32);
            if matches!(command, "unhook" | "-hook") {
                self.reset_grapple(host, actor);
            } else if self.grapple.offhand_fires(key, true) {
                let settings = crate::q2_ctf_grapple::CtfGrappleSettings::default();
                if let Some(_fire) = self.grapple.fire_from_pose(key, false, settings) {
                    let hook = host.create("weapon_grapple");
                    host.set_owner(&hook, Some(actor));
                    host.set_model(&hook, crate::q2_ctf_grapple::GRAPPLE_HOOK_MODEL);
                    host.set_touch(&hook, Some(crate::q2_ctf_grapple::GRAPPLE_TOUCH_CALLBACK));
                    self.grapple
                        .fire_grapple(key, (hook.slot() as i32, hook.generation() as i32));
                }
            }
            return true;
        }
        if !self.states.contains_key(actor) {
            return false;
        }
        let state_team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        let words = args.join(" ");
        match command.to_lowercase().as_str() {
            "ctf-menu" => {
                if args.len() != 1 {
                    return false;
                }
                let action = args[0];
                if matches!(action, "join-red" | "join-blue" | "chase" | "match") && state_team != 0
                {
                    return false;
                }
                if action == "match"
                    && !match_menu_allowed(
                        self.match_.rules.competition,
                        self.match_.state.phase.as_str(),
                    )
                {
                    return false;
                }
                match action {
                    "join-red" | "join-blue" | "observer" | "chase" | "credits" | "match"
                    | "ready" | "notready" | "admin-settings" | "admin-start" | "admin-cancel"
                    | "close" => {
                        self.menu_action(host, actor, action);
                    }
                    _ => return false,
                }
            }
            "ctf-settings" => {
                if args.len() != 2 || !self.states.get(actor).map(|s| s.admin).unwrap_or(false) {
                    return false;
                }
                let key = args[0];
                let value = args[1];
                let dmflags = host.deathmatch_flags();
                let mut settings = CtfAdminSettings {
                    match_minutes: self.match_.rules.match_minutes,
                    setup_minutes: self.match_.rules.setup_minutes,
                    start_seconds: self.match_.rules.start_seconds,
                    weapons_stay: (dmflags & DM_WEAPONS_STAY) != 0,
                    instant_items: (dmflags & DM_INSTANT_ITEMS) != 0,
                    quad_drop: (dmflags & DM_QUAD_DROP) != 0,
                    instant_weapons: self.match_.rules.instant_weapons,
                    match_lock: self.match_.rules.match_lock,
                };
                match key {
                    "matchMinutes" => {
                        settings.match_minutes =
                            settings_number(value).map(|n| n as i32).unwrap_or(-1)
                    }
                    "setupMinutes" => {
                        settings.setup_minutes =
                            settings_number(value).map(|n| n as i32).unwrap_or(-1)
                    }
                    "startSeconds" => {
                        settings.start_seconds =
                            settings_number(value).map(|n| n as i32).unwrap_or(-1)
                    }
                    "weaponsStay" => match settings_bool(value) {
                        Some(v) => settings.weapons_stay = v,
                        None => return false,
                    },
                    "instantItems" => match settings_bool(value) {
                        Some(v) => settings.instant_items = v,
                        None => return false,
                    },
                    "quadDrop" => match settings_bool(value) {
                        Some(v) => settings.quad_drop = v,
                        None => return false,
                    },
                    "instantWeapons" => match settings_bool(value) {
                        Some(v) => settings.instant_weapons = v,
                        None => return false,
                    },
                    "matchLock" => match settings_bool(value) {
                        Some(v) => settings.match_lock = v,
                        None => return false,
                    },
                    _ => return false,
                }
                if (key == "matchMinutes" && settings.match_minutes <= 0)
                    || (key == "setupMinutes" && settings.setup_minutes <= 0)
                    || (key == "startSeconds" && settings.start_seconds <= 0)
                {
                    return false;
                }
                match self.match_.configure(
                    settings.match_minutes as f64,
                    settings.setup_minutes as f64,
                    settings.start_seconds as f64,
                    dmflags,
                    settings.weapons_stay,
                    settings.instant_items,
                    settings.quad_drop,
                    settings.instant_weapons,
                    settings.match_lock,
                ) {
                    Ok((_, flags)) => host.set_deathmatch_flags(flags),
                    Err(_) => return false,
                }
                let name = host.player_name(actor);
                host.print(&format!("{} changed match settings.\n", name), None, "high");
                self.settings_menu(host, actor);
            }
            "team" => self.team_command(host, actor, &words),
            "observer" => self.observer(host, actor),
            "id" => {
                if let Some(state) = self.states.get_mut(actor) {
                    state.id_view = !state.id_view;
                    let text = if state.id_view {
                        "Activating player identication display.\n"
                    } else {
                        "Disabling player identication display.\n"
                    };
                    host.print(text, Some(actor), "high");
                }
            }
            "say_team" | "steam" => self.say_team(host, actor, &words),
            "score" | "help" => {
                let show = !host.player_show_scores(actor);
                host.set_show_scores(actor, show);
                if show {
                    self.scoreboard(host, actor);
                }
            }
            "inven" => {
                if state_team != 0 {
                    return false;
                }
                self.join_menu(host, actor);
            }
            "ready" => {
                self.ready(host, actor, true);
            }
            "notready" => {
                self.ready(host, actor, false);
            }
            "yes" => {
                self.vote(host, actor, true);
            }
            "no" => {
                self.vote(host, actor, false);
            }
            "ghost" => {
                if words.chars().all(|c| c.is_ascii_digit()) && !words.is_empty() {
                    self.restore_ghost(host, actor, words.parse::<i32>().unwrap_or(0));
                }
            }
            "admin" => {
                self.admin(host, actor, &words);
            }
            "stats" => self.stats(host, actor),
            "warp" => self.warp(host, actor, &words),
            "boot" => self.boot(host, actor, &words),
            "playerlist" => {
                let mut text = String::new();
                for player in host.players() {
                    let Some(member) = self.states.get(&player) else {
                        continue;
                    };
                    let now = host.now();
                    let entered = host.player_entered_at(&player);
                    let minutes = ((now - entered) / 60.0).floor() as i32;
                    let seconds = (now - entered) as i32 % 60;
                    let mut line = format!(
                        "{} {}:{:02} {} {} {}{}",
                        host.player_slot(&player) + 1,
                        minutes,
                        seconds,
                        host.player_ping(&player),
                        host.player_score(&player),
                        host.player_name(&player),
                        if member.team == 0 { " (spectator)" } else { "" }
                    );
                    if member.admin {
                        line += " (admin)";
                    }
                    line += "\n";
                    text.push_str(&line);
                }
                let text = text.chars().take(PLAYERLIST_CAP).collect::<String>();
                host.print(&text, Some(actor), "high");
            }
            "drop" => {
                let lower = words.to_lowercase();
                if matches!(lower.as_str(), "flag" | "red flag" | "blue flag") {
                    let taunt = if host.random() < 0.5 {
                        "Only lusers drop flags.\n"
                    } else {
                        "Winners don't drop flags.\n"
                    };
                    host.print(taunt, Some(actor), "high");
                    return true;
                }
                if lower != "tech" {
                    return false;
                }
                if self.ctf_tech_held(host, actor).is_some() {
                    Q2CtfTechs::drop(host, actor, false);
                }
            }
            _ => return false,
        }
        true
    }

    /// `menuAction`.
    pub fn menu_action(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, action: &str) {
        match action {
            "join-red" => {
                self.join(host, actor, 1, false);
            }
            "join-blue" => {
                self.join(host, actor, 2, false);
            }
            "observer" => self.observer(host, actor),
            "chase" => host.chase(actor),
            "match" => {
                self.begin_election(host, actor, "match", "");
            }
            "ready" => {
                self.ready(host, actor, true);
            }
            "notready" => {
                self.ready(host, actor, false);
            }
            "admin-start" => {
                if self.states.get(actor).map(|s| s.admin).unwrap_or(false) {
                    if self.match_.state.phase == MatchPhase::Setup {
                        self.match_.state.phase = MatchPhase::Pregame;
                        self.match_.state.match_time =
                            host.now() + self.match_.rules.start_seconds as f64;
                    } else {
                        let now = host.now();
                        self.match_.setup(now);
                        self.reset_players(host);
                    }
                }
            }
            "admin-cancel" => {
                if self.states.get(actor).map(|s| s.admin).unwrap_or(false) {
                    self.match_.state.phase = MatchPhase::None;
                    self.reset_players(host);
                }
            }
            "admin-settings" => self.settings_menu(host, actor),
            "credits" => host.emit_menu_ctf(
                actor,
                "ThreeWave CTF credits",
                &[
                    ("Design and code: David 'Zoid' Kirsch".to_string(), None),
                    ("id Software Quake II".to_string(), None),
                    ("Close".to_string(), Some("close".to_string())),
                ],
            ),
            "close" => host.emit_menu_ctf(actor, "", &[]),
            _ => {}
        }
    }

    fn begin_election(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, kind: &str, map: &str) {
        let count = host
            .players()
            .iter()
            .filter(|id| self.states.contains_key(*id))
            .count();
        let name = host.player_name(actor);
        let (slot, generation) = (actor.slot() as i32, actor.generation() as i32);
        if let Some(message) =
            self.match_
                .begin_election(kind, (slot, generation), &name, map, count, host.now())
        {
            host.print(&message, None, "chat");
        }
    }

    /// `ready`: readiness flips, pregame halts and openings.
    pub fn ready(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, ready: bool) -> bool {
        let current = self.states.get(actor).map(|s| s.ready).unwrap_or(false);
        if let Some(state) = self.states.get_mut(actor) {
            state.ready = ready;
        }
        let participants: Vec<(i32, bool)> = host
            .players()
            .into_iter()
            .filter_map(|id| {
                let state = self.states.get(&id)?;
                (state.team != 0).then_some((state.team, state.ready))
            })
            .collect();
        let (accepted, halted, started) =
            self.match_.ready(ready, current, &participants, host.now());
        if !accepted {
            return false;
        }
        let name = host.player_name(actor);
        host.print(
            &format!(
                "{} is {}.\n",
                name,
                if ready { "ready" } else { "no longer ready" }
            ),
            None,
            "high",
        );
        if halted {
            host.print("Match halted.\n", None, "chat");
        }
        if started {
            host.print("All players are ready. Match starting.\n", None, "chat");
        }
        true
    }

    /// `vote`: one ballot; passes resolve into setup/warp/admin.
    pub fn vote(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, yes: bool) -> bool {
        let (slot, generation) = (actor.slot() as i32, actor.generation() as i32);
        let voted = self.states.get(actor).map(|s| s.voted).unwrap_or(true);
        let is_self = self
            .match_
            .state
            .election
            .as_ref()
            .map(|e| e.target == (slot, generation))
            .unwrap_or(false);
        // Snapshot the election before the kernel clears it on a pass.
        let snapshot = self
            .match_
            .state
            .election
            .as_ref()
            .map(|e| (e.kind.clone(), e.map.clone(), e.target));
        let Some((passed, action)) = self.match_.vote(yes, is_self, voted, host.now()) else {
            return false;
        };
        if let Some(state) = self.states.get_mut(actor) {
            state.voted = true;
        }
        if !passed {
            let (votes, needed, expires) = self
                .match_
                .state
                .election
                .as_ref()
                .map(|e| (e.votes, e.needed, e.expires))
                .unwrap_or((0, 0, host.now()));
            let left = (expires - host.now()).max(0.0) as i64;
            host.print(
                &format!("Votes: {} Needed: {} Time left: {}s\n", votes, needed, left),
                None,
                "high",
            );
            return true;
        }
        match action {
            crate::q2_ctf_match::VoteAction::RunSetup => {
                let now = host.now();
                self.match_.setup(now);
                self.reset_players(host);
            }
            crate::q2_ctf_match::VoteAction::Warp => {
                if let Some((_, map, _)) = snapshot {
                    host.end_level(Some(map));
                }
            }
            crate::q2_ctf_match::VoteAction::Continue => {}
            crate::q2_ctf_match::VoteAction::GrantAdmin => {
                if let Some((_, _, target)) = snapshot {
                    if let Some(target_actor) = resolve_actor(host, target) {
                        if let Some(state) = self.states.get_mut(&target_actor) {
                            state.admin = true;
                            let name = host.player_name(&target_actor);
                            host.print(&format!("{} has become an admin.\n", name), None, "high");
                        }
                    }
                }
            }
        }
        true
    }

    /// `restoreGhost`: rejoin with a ghost code.
    pub fn restore_ghost(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, code: i32) -> bool {
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(1);
        let exists = self.match_.state.ghosts.iter().any(|g| g.code == code);
        if !self.match_.restore_ghost_gate(team, exists, true) {
            return false;
        }
        let ghost = match self.match_.state.ghosts.iter().find(|g| g.code == code) {
            Some(ghost) => ghost.clone(),
            None => return false,
        };
        if let Some(old) = ghost.actor {
            if let Some(old_actor) = resolve_actor(host, old) {
                if let Some(state) = self.states.get_mut(&old_actor) {
                    state.ghost_code = None;
                }
            }
        }
        if let Some(state) = self.states.get_mut(actor) {
            state.ghost_code = Some(code);
        }
        if let Some(ghost) = self.match_.state.ghosts.iter_mut().find(|g| g.code == code) {
            ghost.actor = Some((actor.slot() as i32, actor.generation() as i32));
        }
        if let Some(state) = self.states.get_mut(actor) {
            state.spawn_state = 0;
        }
        self.join(host, actor, ghost.team, true);
        host.set_score(actor, ghost.score);
        let name = host.player_name(actor);
        host.print(
            &format!(
                "{} has been reinstated to {} team.\n",
                name,
                team_name(ghost.team)
            ),
            None,
            "high",
        );
        true
    }

    /// `admin`: password grant, else an admin election; admins get the menu.
    pub fn admin(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, password: &str) {
        let is_admin = self.states.get(actor).map(|s| s.admin).unwrap_or(false);
        if !is_admin
            && !password.is_empty()
            && !self.match_.rules.admin_password.is_empty()
            && password == self.match_.rules.admin_password
        {
            if let Some(state) = self.states.get_mut(actor) {
                state.admin = true;
            }
            let name = host.player_name(actor);
            host.print(&format!("{} has become an admin.\n", name), None, "high");
        }
        let is_admin = self.states.get(actor).map(|s| s.admin).unwrap_or(false);
        if !is_admin {
            self.begin_election(host, actor, "admin", "");
            return;
        }
        let label = if self.match_.state.phase == MatchPhase::Setup {
            "Force start match"
        } else {
            "Switch to match setup"
        };
        host.emit_menu_ctf(
            actor,
            "Administration Menu",
            &[
                ("Settings".to_string(), Some("admin-settings".to_string())),
                (label.to_string(), Some("admin-start".to_string())),
                ("Cancel".to_string(), Some("close".to_string())),
            ],
        );
    }

    /// `settingsMenu` read-back emit.
    pub fn settings_menu(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        if !self.states.get(actor).map(|s| s.admin).unwrap_or(false) {
            return;
        }
        let dmflags = host.deathmatch_flags();
        let (mm, sm, ss, ws, ii, qd, iw, ml) = self.match_.settings_menu(dmflags);
        host.emit_admin_settings(
            actor,
            &CtfAdminSettings {
                match_minutes: mm,
                setup_minutes: sm,
                start_seconds: ss,
                weapons_stay: ws,
                instant_items: ii,
                quad_drop: qd,
                instant_weapons: iw,
                match_lock: ml,
            },
        );
    }

    /// `warp`: admin warps, others elect.
    pub fn warp(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, requested: &str) {
        let is_admin = self.states.get(actor).map(|s| s.admin).unwrap_or(false);
        match self.match_.warp(requested, is_admin) {
            Some((true, map)) => host.end_level(Some(map)),
            Some((false, map)) => self.begin_election(host, actor, "map", &map),
            None => {
                host.print(
                    &format!(
                        "Available levels: {}\n",
                        self.match_.rules.warp_list.join(" ")
                    ),
                    Some(actor),
                    "high",
                );
            }
        }
    }

    /// `boot`: admin kicks by slot.
    pub fn boot(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, number: &str) {
        let is_admin = self.states.get(actor).map(|s| s.admin).unwrap_or(false);
        let Some(slot) = self.match_.boot(is_admin, number) else {
            return;
        };
        if let Some(target) = host
            .players()
            .into_iter()
            .find(|id| host.player_slot(id) == slot)
        {
            host.kick(&target);
        }
    }

    /// `stats` (`CTFStats`, `ctf/g_ctf.c:3822-3882`): emits `MATCH_SETUP`
    /// `"%s is not ready.\n"` lines, `"No statistics available.\n"` when no
    /// ghosts exist, and the `#|Name|Score|Kills|Death|BasDf|CarDf|Effcy|` table.
    pub fn stats(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let mut text = String::new();
        if self.match_.state.phase == MatchPhase::Setup {
            for player in host.players() {
                if let Some(st) = self.states.get(&player) {
                    if !st.ready && st.team != 0 {
                        let line = format!("{} is not ready.\n", host.player_name(&player));
                        if text.len() + line.len() < PLAYERLIST_CAP.saturating_sub(50) {
                            text.push_str(&line);
                        }
                    }
                }
            }
        }
        let has_active_ghost = self.match_.state.ghosts.iter().any(|g| !g.name.is_empty());
        if !has_active_ghost {
            if !text.is_empty() {
                host.print(&text, Some(actor), "high");
            }
            host.print("No statistics available.\n", Some(actor), "high");
            return;
        }
        text.push_str("  #|Name            |Score|Kills|Death|BasDf|CarDf|Effcy|\n");
        for (idx, ghost) in self.match_.state.ghosts.iter().enumerate() {
            if ghost.name.is_empty() {
                continue;
            }
            let eff = if ghost.deaths + ghost.kills == 0 {
                50
            } else {
                (ghost.kills * 100) / (ghost.kills + ghost.deaths)
            };
            let name: String = ghost.name.chars().take(16).collect();
            let row = format!(
                "{:3}|{:<16}|{:5}|{:5}|{:5}|{:5}|{:5}|{:4}%|\n",
                idx + 1,
                name,
                ghost.score,
                ghost.kills,
                ghost.deaths,
                ghost.base_defense,
                ghost.carrier_defense,
                eff,
            );
            if text.len() + row.len() > PLAYERLIST_CAP.saturating_sub(50) {
                text.push_str("And more...\n");
                host.print(&text, Some(actor), "high");
                return;
            }
            text.push_str(&row);
        }
        host.print(&text, Some(actor), "high");
    }

    /// Held tech classname (`ctfTech` in `presentation.ts`).
    pub fn ctf_tech_held(&self, host: &impl Q2MpHost, actor: &ActorId) -> Option<String> {
        for (classname, _, _, _) in crate::q2_ctf_techs::TECHS {
            if host.inventory_count(actor, &format!("q2:{classname}")) != 0 {
                return Some(classname.to_string());
            }
        }
        None
    }

    /// `scoreboard`: team rows, totals and the compact layout.
    pub fn scoreboard(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let rows_for = |team: i32| -> Vec<MpScoreRow> {
            let mut rows: Vec<MpScoreRow> = host
                .players()
                .into_iter()
                .filter_map(|id| {
                    let state = self.states.get(&id)?;
                    if state.team != team {
                        return None;
                    }
                    Some(MpScoreRow {
                        slot: host.player_slot(&id),
                        name: host.player_name(&id),
                        score: host.player_score(&id),
                        ping: capped_ping(host.player_ping(&id)),
                        carried: carried_ctf_flag(host, &id),
                    })
                })
                .collect();
            rows.sort_by(|a, b| row_cmp((a.score, a.slot), (b.score, b.slot)));
            rows
        };
        let red = rows_for(1);
        let blue = rows_for(2);
        let spectators = rows_for(0);
        let totals = [
            red.iter().map(|r| r.score).sum::<i32>(),
            blue.iter().map(|r| r.score).sum::<i32>(),
        ];
        let mut layout = format!(
            "if 24 xv 8 yv 8 pic 24 endif xv 40 yv 28 string \"{:>4}/{:<3}\" xv 98 yv 12 num 2 18 if 25 xv 168 yv 8 pic 25 endif xv 200 yv 28 string \"{:>4}/{:<3}\" xv 256 yv 12 num 2 20 ",
            totals[0], red.len(), totals[1], blue.len()
        );
        let mut red_shown = 0usize;
        let mut blue_shown = 0usize;
        for index in 0..16 {
            for (rows, x, enemy, shown) in [
                (red.clone(), 0, 2, &mut red_shown),
                (blue.clone(), 160, 1, &mut blue_shown),
            ] {
                if index >= rows.len() {
                    continue;
                }
                let row = &rows[index];
                let y = 42 + index * 8;
                let mut text = format!("ctf {} {} {} {} {} ", x, y, row.slot, row.score, row.ping);
                if row.carried == Some(enemy) {
                    text.push_str(&format!("xv {} yv {} picn sbfctf{} ", x + 56, y, enemy));
                }
                if layout_fits(layout.len(), text.len()) {
                    layout.push_str(&text);
                    *shown += 1;
                }
            }
        }
        let mut y = (red_shown.max(blue_shown) + 1) * 8 + 42;
        if !spectators.is_empty() {
            let header = format!("xv 0 yv {} string2 \"Spectators\" ", y);
            if layout_fits(layout.len(), header.len()) {
                layout.push_str(&header);
                y += 8;
                for (index, row) in spectators.iter().enumerate() {
                    let text = format!(
                        "ctf {} {} {} {} {} ",
                        (index % 2) * 160,
                        y + (index / 2) * 8,
                        row.slot,
                        row.score,
                        row.ping
                    );
                    if layout_fits(layout.len(), text.len()) {
                        layout.push_str(&text);
                    }
                }
            }
        }
        for (total, shown, x) in [(red.len(), red_shown, 8), (blue.len(), blue_shown, 168)] {
            if total > shown {
                let text = format!(
                    "xv {} yv {} string \"..and {} more\" ",
                    x,
                    42 + shown * 8,
                    total - shown
                );
                if layout_fits(layout.len(), text.len()) {
                    layout.push_str(&text);
                }
            }
        }
        let view = CtfScoreboardView {
            red,
            blue,
            spectators,
            captures: [self.match_.state.team1, self.match_.state.team2],
            totals,
            layout,
        };
        host.emit_scoreboard_ctf(actor, &view);
    }

    /// `identify`: trace + alignment cone.
    pub fn identify(&self, host: &impl Q2MpHost, actor: &ActorId) -> Option<ActorId> {
        let origin = host.entity(actor)?.origin;
        let forward = crate::q2_entities::movedir(host.player_view_angles(actor));
        let trace = host.trace(
            origin,
            vadd(origin, vscale(forward, 1024.0)),
            Some(actor),
            3,
        );
        if trace.hit_player {
            if let Some(hit) = trace.hit_actor {
                return Some(hit);
            }
        }
        let mut best: Option<ActorId> = None;
        let mut alignment = 0.9f64;
        for candidate in host.players() {
            if candidate == *actor {
                continue;
            }
            let Some(other) = host.entity(&candidate) else {
                continue;
            };
            if other.solid == "none" {
                continue;
            }
            let dir = vsub(other.origin, origin);
            let len = vlen(dir);
            if len == 0.0 {
                continue;
            }
            let dot = crate::q2_mp_ctf::vdot(forward, vscale(dir, 1.0 / len));
            if id_beats(dot, alignment, true) && ctf_can_see(host, &candidate, actor) {
                best = Some(candidate);
                alignment = dot;
            }
        }
        best
    }

    /// `hud`: flag/tech/id/blink/status view.
    pub fn hud(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let state = match self.states.get(actor) {
            Some(state) => state.clone(),
            None => return,
        };
        let waiting = host
            .players()
            .iter()
            .filter(|id| {
                self.states
                    .get(*id)
                    .map(|s| s.team != 0 && !s.ready)
                    .unwrap_or(false)
            })
            .count();
        let status = self.match_.status(host.now(), waiting);
        let blink = blink_bit(host.now());
        let blink_team = blink_team(
            self.match_.state.last_flag_capture,
            host.now(),
            blink,
            self.match_.state.last_capture_team.unwrap_or(0),
        );
        let view = CtfHudView {
            team: state.team,
            captures: [self.match_.state.team1, self.match_.state.team2],
            flag_states: [
                Q2CtfFlags::flag_state(host, 1).to_string(),
                Q2CtfFlags::flag_state(host, 2).to_string(),
            ],
            carried: carried_ctf_flag(host, actor),
            tech: self.ctf_tech_held(host, actor),
            id_target: if state.id_view {
                self.identify(host, actor)
            } else {
                None
            },
            blink_team,
            status,
        };
        host.emit_hud_ctf(actor, &view);
    }

    /// `joinMenu`: team counts + lock/force gates.
    pub fn join_menu(&self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let phase = self.match_.state.phase;
        let locked = self.match_.rules.match_lock
            && (phase == MatchPhase::Pregame || phase == MatchPhase::Game);
        let mut counts = [0i32, 0i32];
        for player in self.states.values() {
            if player.team == 1 {
                counts[0] += 1;
            } else if player.team == 2 {
                counts[1] += 1;
            }
        }
        host.emit_menu_ctf(
            actor,
            "ThreeWave Capture the Flag",
            &[
                (
                    format!("Join Red Team ({})", counts[0]),
                    if locked || self.match_.rules.force_join == "blue" {
                        None
                    } else {
                        Some("join-red".to_string())
                    },
                ),
                (
                    format!("Join Blue Team ({})", counts[1]),
                    if locked || self.match_.rules.force_join == "red" {
                        None
                    } else {
                        Some("join-blue".to_string())
                    },
                ),
                ("Chase Camera".to_string(), Some("chase".to_string())),
                ("Credits".to_string(), Some("credits".to_string())),
                (
                    "Request match".to_string(),
                    if match_menu_allowed(self.match_.rules.competition, phase.as_str()) {
                        Some("match".to_string())
                    } else {
                        None
                    },
                ),
                ("Close".to_string(), Some("close".to_string())),
            ],
        );
    }

    /// `location`: nearest visible flagged thing.
    pub fn location(&self, host: &impl Q2MpHost, actor: &ActorId) -> String {
        let origin = host
            .entity(actor)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let mut candidates: Vec<(ActorId, i32, f64, bool)> = Vec::new();
        for (classname, priority) in LOCATION_PRIORITIES {
            if classname == "unused" {
                continue;
            }
            for id in host.find_classname(classname) {
                let Some(body) = host.entity(&id) else {
                    continue;
                };
                let distance = vlen(vsub(body.origin, origin));
                if !location_in_range(distance) {
                    continue;
                }
                let visible = ctf_can_see(host, &id, actor);
                candidates.push((id, priority, distance, visible));
            }
        }
        candidates.sort_by(|a, b| {
            b.3.cmp(&a.3)
                .then(if a.3 {
                    a.1.cmp(&b.1)
                } else {
                    std::cmp::Ordering::Equal
                })
                .then(a.2.total_cmp(&b.2))
        });
        let Some((hot, _, _, _)) = candidates.into_iter().next() else {
            return "nowhere".to_string();
        };
        let hot_classname = host.entity(&hot).map(|s| s.classname).unwrap_or_default();
        let hot_origin = host
            .entity(&hot)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let mut team = String::new();
        let duplicate = host
            .find_classname(&hot_classname)
            .iter()
            .any(|id| *id != hot);
        if duplicate {
            let red = Q2CtfFlags::base(host, 1);
            let blue = Q2CtfFlags::base(host, 2);
            if let (Some(red_id), Some(blue_id)) = (red, blue) {
                let one = vlen(vsub(
                    hot_origin,
                    host.entity(&red_id)
                        .map(|s| s.origin)
                        .unwrap_or([0.0, 0.0, 0.0]),
                ));
                let two = vlen(vsub(
                    hot_origin,
                    host.entity(&blue_id)
                        .map(|s| s.origin)
                        .unwrap_or([0.0, 0.0, 0.0]),
                ));
                team = if one < two {
                    "red ".to_string()
                } else if one > two {
                    "blue ".to_string()
                } else {
                    String::new()
                };
            }
        }
        let delta = vsub(origin, hot_origin);
        let where_ = if delta[2].abs() > delta[0].abs() && delta[2].abs() > delta[1].abs() {
            if delta[2] > 0.0 {
                "above"
            } else {
                "below"
            }
        } else {
            "near"
        };
        let bounds_min_z = host.entity(actor).map(|s| s.bounds_min[2]).unwrap_or(-15.0);
        let water = if host.point_contents(vadd(origin, [0.0, 0.0, bounds_min_z + 1.0])) & 56 != 0 {
            "in the water "
        } else {
            ""
        };
        let name = host
            .item_name(&hot_classname)
            .unwrap_or(hot_classname.clone());
        format!("{}{} the {}{}", water, where_, team, name)
    }

    /// `sayTeam`: `%`-expansions to the team channel.
    pub fn say_team(&self, host: &mut impl Q2MpHost, actor: &ActorId, words: &str) {
        if !host.chat_allowed(actor) {
            return;
        }
        let team = self.states.get(actor).map(|s| s.team).unwrap_or(0);
        let health = host.health(actor);
        fn expanded(
            orchestrator: &Q2Ctf,
            host: &impl Q2MpHost,
            actor: &ActorId,
            health: i32,
            key: char,
        ) -> String {
            match key.to_ascii_lowercase() {
                'l' => orchestrator.location(host, actor),
                'a' => {
                    let (kind, points) = host.armor(actor);
                    let power = match host.powered_armor(actor) {
                        Some((kind, cells)) if kind != "none" && cells > 0 => format!(
                            "Power {} with {} cells",
                            if kind == "screen" { "Screen" } else { "Shield" },
                            cells
                        ),
                        _ => String::new(),
                    };
                    let conventional = if kind == "none" || points <= 0 {
                        String::new()
                    } else if kind == "q2" {
                        let armor_class = host
                            .worn_armor_classname(actor)
                            .unwrap_or_else(|| "q2:item_armor_jacket".to_string());
                        format!(
                            "{} units of {}",
                            points,
                            host.item_name(&armor_class)
                                .unwrap_or_else(|| "armor".to_string())
                        )
                    } else {
                        format!("{} armor", points)
                    };
                    let combined = [power, conventional]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" and ");
                    if combined.is_empty() {
                        "no armor".to_string()
                    } else {
                        combined
                    }
                }
                'h' => {
                    if health <= 0 {
                        "dead".to_string()
                    } else {
                        format!("{} health", health)
                    }
                }
                't' => match orchestrator
                    .ctf_tech_held(host, actor)
                    .as_deref()
                    .and_then(tech_name)
                {
                    Some(name) => format!("the {}", name),
                    None => "no powerup".to_string(),
                },
                'w' => match host.selected_weapon(actor) {
                    Some(weapon) => host.item_name(&weapon).unwrap_or(weapon.clone()),
                    None => "none".to_string(),
                },
                'n' => {
                    let names: Vec<String> = host
                        .players()
                        .into_iter()
                        .filter(|id| *id != *actor)
                        .filter(|id| ctf_can_see(host, id, actor))
                        .map(|id| host.player_name(&id))
                        .collect();
                    match names.len() {
                        0 => "no one".to_string(),
                        1 => names[0].clone(),
                        _ => format!(
                            "{} and {}",
                            names[..names.len() - 1].join(", "),
                            names[names.len() - 1]
                        ),
                    }
                }
                _ => key.to_string(),
            }
        }
        let words = {
            let mut w = words.to_string();
            if w.starts_with('"') {
                w = w[1..].to_string();
                if w.ends_with('"') {
                    w = w[..w.len() - 1].to_string();
                }
            }
            w
        };
        let mut text = String::new();
        let mut expansions: HashMap<char, String> = HashMap::new();
        let chars: Vec<char> = words.chars().collect();
        let mut index = 0usize;
        while index < chars.len() && text.len() < 1023 {
            let ch = chars[index];
            let next = chars.get(index + 1).copied();
            if ch != '%' || next.is_none() || next == Some('\n') {
                text.push(ch);
                index += 1;
                continue;
            }
            let key = next.unwrap();
            let value = expansions
                .entry(key)
                .or_insert_with(|| expanded(self, host, actor, health, key))
                .clone();
            text.push_str(&value);
            index += 2;
        }
        let text: String = text.chars().take(1023).collect();
        let name = host.player_name(actor);
        for player in host.players() {
            if self.states.get(&player).map(|s| s.team) == Some(team) {
                host.print(&format!("({}): {}\n", name, text), Some(&player), "chat");
            }
        }
    }

    /// `capture` (`captureQ2Ctf`): checkpoint over states + match; grapple
    /// equipment states (grapple-owned) merge in by saved actor, missing
    /// entries capture as the default fly state. Secret rules
    /// (`adminPassword`/`warpList`) never enter the checkpoint.
    pub fn capture(&self, grapple: &[(SavedActor, SavedCtfGrapple)]) -> Q2CtfCheckpoint {
        let mut players: Vec<(SavedActor, Q2CtfPlayerState)> = self
            .states
            .iter()
            .map(|(actor, state)| {
                (
                    SavedActor {
                        slot: actor.slot() as i32,
                        generation: actor.generation() as i32,
                    },
                    state.clone(),
                )
            })
            .collect();
        players.sort_by_key(|(saved, _)| (saved.slot, saved.generation));
        capture_ctf_state(&self.match_.rules, &self.match_.state, &players, grapple)
    }

    /// `restore` (`restoreQ2Ctf`): every saved player must resolve to a
    /// live shared player + entity first; only then are states, rules
    /// (secrets preserved) and match replaced. Returns the restored
    /// grapple equipment states for the grapple owner (classic grapple
    /// prediction is applied there).
    pub fn restore(
        &mut self,
        host: &impl Q2MpHost,
        checkpoint: &Q2CtfCheckpoint,
    ) -> Result<Vec<(ActorId, CtfGrappleState)>, String> {
        let (match_state, players, grapple) = restore_ctf_state(checkpoint)?;
        let mut resolved: Vec<(ActorId, Q2CtfPlayerState)> = Vec::with_capacity(players.len());
        for (saved, state) in players {
            let actor = resolve_actor(host, (saved.slot, saved.generation))
                .filter(|actor| host.entity(actor).is_some())
                .ok_or_else(|| RESTORE_ERROR.to_string())?;
            resolved.push((actor, state));
        }
        let mut restored_grapple: Vec<(ActorId, CtfGrappleState)> =
            Vec::with_capacity(grapple.len());
        for (actor, _) in &resolved {
            let saved = SavedActor {
                slot: actor.slot() as i32,
                generation: actor.generation() as i32,
            };
            if let Some((_, saved_grapple)) = grapple.iter().find(|(entry, _)| *entry == saved) {
                let state =
                    restore_ctf_grapple(saved_grapple, &|hook| resolve_grapple_hook(host, hook))?;
                restored_grapple.push((actor.clone(), state));
            }
        }
        let rules = &checkpoint.rules;
        self.match_.rules.force_join = rules.force_join.clone();
        self.match_.rules.competition = rules.competition;
        self.match_.rules.match_lock = rules.match_lock;
        self.match_.rules.election_percentage = rules.election_percentage as i32;
        self.match_.rules.match_minutes = rules.match_minutes as i32;
        self.match_.rules.setup_minutes = rules.setup_minutes as i32;
        self.match_.rules.start_seconds = rules.start_seconds as i32;
        self.match_.rules.capture_limit = rules.capture_limit;
        self.match_.rules.instant_weapons = rules.instant_weapons;
        self.match_.state = match_state;
        self.states.clear();
        self.states.extend(resolved);
        Ok(restored_grapple)
    }
}

/// Whether a callback name belongs to the CTF think set. Mirrors
/// `q2_deathball::is_deathball_think` / `q2_mines::is_mine_think`.
pub fn is_ctf_think(name: &str) -> bool {
    CTF_THINK.contains(&name)
}

/// Whether a callback name belongs to the CTF touch set. Mirrors
/// `q2_deathball::is_deathball_touch` / `q2_mines::is_mine_touch`.
pub fn is_ctf_touch(name: &str) -> bool {
    CTF_TOUCH.contains(&name)
}

/// Whether a callback name belongs to the CTF die set. Mirrors
/// `q2_deathball::is_deathball_die` / `q2_mines::is_mine_die`.
pub fn is_ctf_die(name: &str) -> bool {
    CTF_DIE.contains(&name)
}

/// Register the CTF callbacks (TS `callbacks` getter: flag/tech/banner
/// think, flag/teleporter touch, grapple die). Mirrors
/// `q2_deathball::register_deathball_live`. Idempotent: re-registering
/// the same names is `Ok`. The grapple-equipment `CTFGrappleTouch`
/// touch is equipment-owned and is registered by the grapple layer.
pub fn register_ctf_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in &CTF_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in &CTF_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in &CTF_DIE {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    Ok(())
}

/// Teleporter `enemy` sound slot (`trigger_teleport` creates the buddy).
fn snapshot_teleport_enemy(snapshot: &crate::q2_mp_ctf::Q2MpEntity) -> Option<ActorId> {
    snapshot.enemy.clone()
}

/// `userinfo` value lookup (`q2Userinfo` token pairs).
pub fn userinfo_get(userinfo: &str, key: &str) -> Option<String> {
    let tokens: Vec<&str> = userinfo
        .split('\\')
        .filter(|token| !token.is_empty())
        .collect();
    let mut index = 0usize;
    while index + 1 < tokens.len() {
        if tokens[index].eq_ignore_ascii_case(key) {
            return Some(tokens[index + 1].to_string());
        }
        index += 2;
    }
    None
}

/// Resolve a saved `(slot, generation)` pair to the live actor via the host.
pub fn resolve_actor(host: &impl Q2MpHost, pair: (i32, i32)) -> Option<ActorId> {
    host.players()
        .into_iter()
        .find(|id| id.slot() as i32 == pair.0 && id.generation() as i32 == pair.1)
}

/// Resolve a saved grapple hook (`grapple` classname) to its live
/// `(slot, generation)` pair (`restoreCtfGrapple` resolution).
pub fn resolve_grapple_hook(
    host: &impl Q2MpHost,
    saved: &crate::q2_checkpoint::SavedActor,
) -> Option<(i32, i32)> {
    host.find_classname("grapple")
        .into_iter()
        .find(|id| id.slot() as i32 == saved.slot && id.generation() as i32 == saved.generation)
        .map(|_| (saved.slot, saved.generation))
}
