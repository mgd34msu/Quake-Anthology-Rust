// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF flag kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/flags.ts`: home checks, frame
//! waves, assist windows, and defense points.

/// At-home distance.
pub const AT_HOME_DISTANCE: f64 = 32.0;
/// Wave return seconds.
pub const RETURN_SECONDS: f64 = 30.0;
/// Stolen sound throttle.
pub const STOLEN_THROTTLE: f64 = 8.0;
/// Wave sound volume.
pub const WAVE_VOLUME: f64 = 0.8;
/// Pickup sound volume.
pub const PICKUP_VOLUME: f64 = 0.7;
/// Flag capacity.
pub const FLAG_CAPACITY: i32 = 32767;
/// Flag frame base.
pub const FLAG_FRAME_BASE: i32 = 173;
/// Flag frame cycle.
pub const FLAG_FRAME_CYCLE: i32 = 16;
/// Suppress-spawn flag.
pub const SUPPRESS_FLAG: i32 = 256;
/// Suppress removal radius.
pub const SUPPRESS_RADIUS: f64 = 256.0;
/// Capture score.
pub const SCORE_CAPTURE: i32 = 5;
/// Return score / assist score.
pub const SCORE_RETURN: i32 = 1;
/// Team bonus base.
pub const BONUS_BASE: i32 = 10;
/// Bonus scaling flag.
pub const BONUS_FLAG: i32 = 512;
/// Assist windows: kill-carrier 6, return 3, defend 2 (return assist 6).
pub const ASSIST_KILL_WINDOW: f64 = 6.0;
pub const ASSIST_RETURN_WINDOW: f64 = 3.0;
pub const ASSIST_DEFEND_WINDOW: f64 = 2.0;
/// Defense radii: flag 800, base 600, flag-body 400, carrier 500.
pub const DEF_FLAG_RADIUS: f64 = 800.0;
pub const DEF_BASE_RADIUS: f64 = 600.0;
pub const DEF_FLAG_BODY_RADIUS: f64 = 400.0;
pub const DEF_CARRIER_RADIUS: f64 = 500.0;
/// Carrier-defense aggression window.
pub const DEF_AGGRESSION_WINDOW: f64 = 2.0;
/// Defense points: flag 2, base 1, carrier 3 (aggressive) / 2 (near).
pub const POINTS_FLAG_DEF: i32 = 2;
pub const POINTS_BASE_DEF: i32 = 1;
pub const POINTS_CARRIER_AGGRO: i32 = 3;
pub const POINTS_CARRIER_NEAR: i32 = 2;
pub const POINTS_CARRIER_FRAG: i32 = 2;

/// At home: distance from pos1 <= 32.
pub fn at_home(distance: f64) -> bool {
    distance <= AT_HOME_DISTANCE
}

/// Flag state: base at home and solid, taken solid-none, else dropped.
pub fn flag_state(at_home_flag: bool, solid_none: bool, null_flag: bool) -> &'static str {
    if null_flag || (at_home_flag && !solid_none) {
        "base"
    } else if solid_none {
        "taken"
    } else {
        "dropped"
    }
}

/// Wave frame: 173 + ((frame - 172) % 16).
pub fn wave_frame(frame: i32) -> i32 {
    FLAG_FRAME_BASE + ((frame - 172) % FLAG_FRAME_CYCLE)
}

/// Return due: timestamped and past 30s with an inactive/no owner.
pub fn return_due(timestamp: f64, now: f64) -> bool {
    timestamp != 0.0 && now > timestamp + RETURN_SECONDS
}

/// Stolen sound due.
pub fn stolen_due(last: f64, now: f64) -> bool {
    now > last + STOLEN_THROTTLE
}

/// Assist due within a window.
pub fn assist_due(event: f64, now: f64, window: f64) -> bool {
    now < event + window
}

/// Team bonus: 10 scaled by enemies/allies with the bonus flag.
pub fn team_bonus(allies: i32, enemies: i32, scaling: bool) -> i32 {
    if scaling {
        ((BONUS_BASE as i64 * enemies as i64) / allies as i64) as i32
    } else {
        BONUS_BASE
    }
}

/// Defense near check.
pub fn defense_near(distance: f64, radius: f64) -> bool {
    distance < radius
}

/// Carrier-defense points: aggressive 3, near 2.
pub fn carrier_defense_points(aggressive: bool) -> i32 {
    if aggressive {
        POINTS_CARRIER_AGGRO
    } else {
        POINTS_CARRIER_NEAR
    }
}

/// Flag spawn suppress radius.
pub fn suppress_in(radius_ok: bool) -> bool {
    radius_ok
}

// ---------------------------------------------------------------------------
// Live layer (`LmctfFlags` in `flags.ts`): flag entity/inventory/print
// orchestration over the home/wave/assist kernels above, driven through
// the shared [`Q2MpHost`] seam.
// ---------------------------------------------------------------------------

use crate::q2_lmctf_types::{lmctf_stat, LmctfPlayerState, LmctfRules};
use crate::q2_mp_ctf::{vadd, vlen, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Flag body bounds (`bounds` in `flags.ts`).
pub const FLAG_BOUNDS_MIN: [f64; 3] = [-15.0, -15.0, -15.0];
pub const FLAG_BOUNDS_MAX: [f64; 3] = [15.0, 15.0, 33.0];

/// `lmctfActive` (`types.ts`): connected, not spectator, teamed in
/// deathmatch, live.
pub fn lmctf_active(
    host: &impl Q2MpHost,
    states: &HashMap<ActorId, LmctfPlayerState>,
    actor: &ActorId,
) -> bool {
    let Some(state) = states.get(actor) else {
        return false;
    };
    host.player_connected(actor)
        && !host.player_spectator(actor)
        && (state.team != 0 || !host.deathmatch_mode())
        && host.is_live(actor)
}

/// `lmctfScore` (`types.ts`): shared score + `score` stat + score-log emit.
pub fn lmctf_score(
    host: &mut impl Q2MpHost,
    states: &mut HashMap<ActorId, LmctfPlayerState>,
    can_score: bool,
    actor: &ActorId,
    amount: i32,
    name: &str,
    victim: Option<&ActorId>,
) {
    host.add_score(actor, amount);
    if let Some(state) = states.get_mut(actor) {
        lmctf_stat(can_score, state, "score", amount);
    }
    let now = host.now();
    host.emit_score_log(actor, victim, name, amount, now);
}

/// `lmctfName` / `lmctfPrint` (`types.ts`).
pub fn lmctf_name(host: &impl Q2MpHost, actor: &ActorId) -> String {
    host.player_name(actor)
}
pub fn lmctf_print(host: &mut impl Q2MpHost, text: &str, target: Option<&ActorId>) {
    host.print(text, target, "high");
}

/// `LmctfFlags` live class (`flags.ts`).
#[derive(Clone, Debug, Default)]
pub struct LmctfFlags {
    flags: HashMap<i32, ActorId>,
    last_taken_sound: f64,
}

impl LmctfFlags {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn think_callbacks() -> [&'static str; 2] {
        ["lmctf:ctf_flagwave", "lmctf:Drop_Flag_Think"]
    }
    pub fn touch_callbacks() -> [&'static str; 2] {
        ["lmctf:ctf_flagtouch", "lmctf:Flag_DropTouch"]
    }

    /// Team → flag actor.
    pub fn flag(&self, host: &impl Q2MpHost, team: i32) -> Option<ActorId> {
        self.flags
            .get(&team)
            .cloned()
            .filter(|id| host.entity(id).is_some())
    }

    /// Carried `q2:flag` → the enemy flag entity.
    pub fn carried(
        &self,
        host: &impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
    ) -> Option<ActorId> {
        let team = states.get(actor).map(|s| s.team)?;
        if team == 0 || host.inventory_count(actor, "q2:flag") == 0 {
            return None;
        }
        self.flag(host, if team == 1 { 2 } else { 1 })
    }

    /// At-home check (pos1 distance).
    pub fn at_home(host: &impl Q2MpHost, flag: &ActorId) -> bool {
        let Some(body) = host.entity(flag) else {
            return false;
        };
        at_home(vlen(vsub(body.pos1, body.origin)))
    }

    /// Location state (`state`).
    pub fn flag_state(&self, host: &impl Q2MpHost, team: i32) -> &'static str {
        match self.flag(host, team) {
            None => "base",
            Some(flag) => {
                let snapshot = host.entity(&flag).unwrap_or_default();
                flag_state(Self::at_home(host, &flag), snapshot.solid == "none", false)
            }
        }
    }

    fn properties(host: &mut impl Q2MpHost, flag: &ActorId) {
        host.set_visible(flag, true);
        host.set_owner(flag, None);
        host.set_timestamp(flag, 0.0);
        host.set_touch(flag, Some("lmctf:ctf_flagtouch"));
        let origin = host
            .entity(flag)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let end = host
            .trace(origin, vadd(origin, [0.0, 0.0, -128.0]), Some(flag), 3)
            .end;
        host.move_entity(flag, end, [0.0, 0.0, 0.0], FLAG_BOUNDS_MIN, FLAG_BOUNDS_MAX);
        host.set_solid(flag, "trigger");
        host.set_motion(flag, "toss");
        host.show(flag);
        host.schedule(flag, 0.1, "lmctf:ctf_flagwave");
    }

    /// `reset`: re-home a flag and clear the carrier.
    pub fn reset(host: &mut impl Q2MpHost, flag: Option<&ActorId>, player: Option<&ActorId>) {
        if let Some(flag) = flag {
            if let Some(snapshot) = host.entity(flag) {
                host.set_origin(flag, snapshot.pos1);
                host.set_angles(flag, snapshot.pos2);
            }
            Self::properties(host, flag);
        }
        if let Some(player) = player {
            if host.entity(player).is_some() {
                let effects = host.entity(player).map(|s| s.effects).unwrap_or(0);
                host.set_effects(player, effects & !(0x40000 | 0x80000 | 0x100));
                host.set_model3(player, "");
                let count = host.inventory_count(player, "q2:flag");
                host.inventory_consume(player, "q2:flag", count);
                host.show(player);
            }
        }
    }

    /// `resetAll`: re-home both flags.
    pub fn reset_all(&self, host: &mut impl Q2MpHost) {
        for team in [1, 2] {
            let flag = self.flag(host, team);
            let owner = flag
                .as_ref()
                .and_then(|id| host.entity(id))
                .and_then(|s| s.owner);
            Self::reset(host, flag.as_ref(), owner.as_ref());
        }
    }

    /// Farthest spot from `from` among deathmatch + first flag spots.
    fn farthest(host: &impl Q2MpHost, from: &ActorId) -> Option<ActorId> {
        let mut candidates = host.find_classname("info_player_deathmatch");
        if let Some(red) = host.find_classname("info_flag_red").into_iter().next() {
            candidates.push(red);
        }
        if let Some(blue) = host.find_classname("info_flag_blue").into_iter().next() {
            candidates.push(blue);
        }
        let from_origin = host
            .entity(from)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let mut best: Option<ActorId> = None;
        let mut distance = 0.0;
        for candidate in candidates {
            let origin = host
                .entity(&candidate)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let current = vlen(vsub(from_origin, origin));
            if current > distance {
                best = Some(candidate);
                distance = current;
            }
        }
        best.or_else(|| {
            host.find_classname("info_player_deathmatch")
                .into_iter()
                .next()
        })
    }

    /// `spawnFlag`: create the team flag from its spot (or farthest fallback).
    fn spawn_flag(&mut self, host: &mut impl Q2MpHost, team: i32, rules: &LmctfRules) {
        if self.flag(host, team).is_some()
            || !host.deathmatch_mode()
            || (rules.ctf_flags & SUPPRESS_FLAG) != 0
        {
            return;
        }
        let classname = if team == 1 {
            "info_flag_red"
        } else {
            "info_flag_blue"
        };
        let mut spot = host.find_classname(classname).into_iter().next();
        if spot.is_none() {
            spot = host
                .find_classname("info_player_deathmatch")
                .into_iter()
                .next();
            if let Some(first) = spot.clone() {
                spot = Self::farthest(host, &first);
            }
            if team == 2 {
                if let Some(current) = spot.clone() {
                    spot = Self::farthest(host, &current);
                }
            }
            spot = spot.or_else(|| {
                let names: &[&str] = if team == 1 {
                    &["info_player_start"]
                } else {
                    &["target_changelevel"]
                };
                host.find_classname(names[0]).into_iter().next()
            });
            let Some(spot_id) = spot.clone() else {
                return;
            };
            host.set_classname(&spot_id, classname);
            let effects = host.entity(&spot_id).map(|s| s.effects).unwrap_or(0);
            host.set_effects(&spot_id, effects | 0x100);
            let render = host.entity(&spot_id).map(|s| s.render_flags).unwrap_or(0);
            host.set_render_flags(&spot_id, render | if team == 1 { 1024 } else { 4096 });
            host.show(&spot_id);
            spot = Some(spot_id);
        }
        let Some(spot_id) = spot else {
            return;
        };
        let body = host.entity(&spot_id).unwrap_or_default();
        let flag = host.create("flag");
        host.set_count(&flag, team);
        host.set_model(
            &flag,
            if team == 1 {
                "players/male/flag1.md2"
            } else {
                "players/male/flag2.md2"
            },
        );
        host.set_effects(&flag, if team == 1 { 0x40000 } else { 0x80000 });
        host.set_frame(&flag, if rules.flag_init { FLAG_FRAME_BASE } else { 0 });
        host.set_pos1(&flag, body.origin);
        host.set_pos2(&flag, body.angles);
        self.flags.insert(team, flag.clone());
        Self::reset(host, Some(&flag), None);
        Self::properties(host, &flag);
        for spawn in host.find_classname("info_player_deathmatch") {
            let origin = host
                .entity(&spawn)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if vlen(vsub(origin, body.origin)) <= SUPPRESS_RADIUS {
                host.remove(&spawn);
            }
        }
    }

    /// `spawn`: `info_flag_red`/`info_flag_blue` spawn dmspot pedestal (`lmctf60/g_misc.c:1961-1976`);
    /// `flag` entities register.
    pub fn spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        if snapshot.classname == "info_flag_red" || snapshot.classname == "info_flag_blue" {
            let is_red = snapshot.classname == "info_flag_red";
            if (snapshot.spawnflags & 1) == 0 {
                host.set_model(actor, "models/objects/dmspot/tris.md2");
            }
            let solid = if (snapshot.spawnflags & 2) == 0 {
                "box"
            } else {
                "none"
            };
            host.set_solid(actor, solid);
            let mins = [-32.0, -32.0, -24.0];
            let maxs = [32.0, 32.0, -16.0];
            let drop_end = [
                snapshot.origin[0],
                snapshot.origin[1],
                snapshot.origin[2] - 128.0,
            ];
            let trace = host.trace_box(snapshot.origin, drop_end, mins, maxs, Some(actor), 1);
            host.move_entity(actor, trace.end, [0.0, 0.0, 0.0], mins, maxs);
            host.set_effects(actor, snapshot.effects | 0x100);
            host.set_render_flags(
                actor,
                snapshot.render_flags | if is_red { 1024 } else { 4096 },
            );
            host.show(actor);
            return true;
        }
        if snapshot.classname != "flag" {
            return false;
        }
        if snapshot.count == 1 || snapshot.count == 2 {
            self.flags.insert(snapshot.count, actor.clone());
            Self::properties(host, actor);
        }
        true
    }

    /// `postSpawn`: spawn both team flags.
    pub fn post_spawn(&mut self, host: &mut impl Q2MpHost, rules: &LmctfRules) {
        self.spawn_flag(host, 1, rules);
        self.spawn_flag(host, 2, rules);
    }

    fn flag_team_of(host: &impl Q2MpHost, flag: &ActorId) -> Option<i32> {
        host.entity(flag)
            .map(|s| s.count)
            .filter(|c| *c == 1 || *c == 2)
    }

    fn announce(
        &self,
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        team: i32,
        own: &str,
        other: &str,
    ) {
        for actor in host.players() {
            let text = if states.get(&actor).map(|s| s.team) == Some(team) {
                own
            } else {
                other
            };
            lmctf_print(host, text, Some(&actor));
        }
    }

    fn sound(host: &mut impl Q2MpHost, flag: &ActorId, path: &str, volume: f64) {
        host.entity_sound(flag, path, 5, volume, 0);
    }

    /// `ctf_flagwave`: animation wave + 30s dropped-flag return.
    pub fn wave(
        &self,
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        flag: &ActorId,
    ) {
        if let Some(snapshot) = host.entity(flag) {
            if snapshot.solid != "none" {
                host.set_frame(flag, wave_frame(snapshot.frame));
                host.show(flag);
            }
        }
        host.schedule(flag, 0.1, "lmctf:ctf_flagwave");
        let Some(snapshot) = host.entity(flag) else {
            return;
        };
        if !return_due(snapshot.timestamp, host.now()) {
            return;
        }
        let owner_active = match snapshot.owner.as_ref() {
            None => false,
            Some(owner) => lmctf_active(host, states, owner),
        };
        if snapshot.owner.is_some() && owner_active {
            return;
        }
        match Self::flag_team_of(host, flag) {
            Some(1) => Self::sound(host, flag, "ctf/r_returned.wav", WAVE_VOLUME),
            Some(2) => Self::sound(host, flag, "ctf/b_returned.wav", WAVE_VOLUME),
            _ => {}
        }
        Self::reset(host, Some(flag), None);
    }

    /// `ctf_flagtouch` / `Flag_DropTouch` dispatch.
    pub fn touch(
        &mut self,
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        rules: &LmctfRules,
        flags_touchable: bool,
        can_score: bool,
        flag: &ActorId,
        picker: &ActorId,
        dropped_touch: bool,
    ) -> bool {
        if dropped_touch {
            if let Some(snapshot) = host.entity(flag) {
                if snapshot.owner.as_ref() == Some(picker) {
                    return false;
                }
            }
        }
        self.pickup(
            host,
            states,
            rules,
            flags_touchable,
            can_score,
            flag,
            picker,
        )
    }

    /// `Drop_Flag_Think`: the tossed flag becomes touchable.
    pub fn dropped_think(host: &mut impl Q2MpHost, flag: &ActorId) {
        host.set_owner(flag, None);
        host.set_touch(flag, Some("lmctf:ctf_flagtouch"));
        host.schedule(flag, 0.1, "lmctf:ctf_flagwave");
    }

    /// `drop`: toss the carried flag (reset + `lmctfToss`).
    pub fn drop(
        &self,
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        can_score: bool,
        player: &ActorId,
    ) {
        let Some(flag) = self.carried(host, states, player) else {
            return;
        };
        Self::reset(host, Some(&flag), Some(player));
        Self::properties(host, &flag);
        host.set_owner(&flag, Some(player));
        host.set_touch(&flag, Some("lmctf:Flag_DropTouch"));
        host.schedule(&flag, 1.0, "lmctf:Drop_Flag_Think");
        let origin_body = host
            .entity(player)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let forward = crate::q2_entities::movedir(host.player_view_angles(player));
        let origin = crate::q2_lmctf_types::toss_origin(origin_body, forward);
        let end = host
            .trace(
                origin_body,
                origin,
                Some(player),
                crate::q2_lmctf_types::TOSS_MASK,
            )
            .end;
        let velocity = crate::q2_lmctf_types::toss_velocity(forward);
        host.move_entity(&flag, end, velocity, FLAG_BOUNDS_MIN, FLAG_BOUNDS_MAX);
        host.set_timestamp(&flag, host.now());
        if let Some(state) = states.get_mut(player) {
            lmctf_stat(can_score, state, "flag-lost", 1);
        }
        lmctf_score(host, states, can_score, player, 0, "FC LostFlag", None);
        let team = Self::flag_team_of(host, &flag).unwrap_or(0);
        let name = lmctf_name(host, player);
        lmctf_print(
            host,
            &format!(
                "{} lost the {} flag.\n",
                name,
                if team == 1 { "red" } else { "blue" }
            ),
            None,
        );
    }

    /// `pickup`: return / capture / steal an LMCTF flag.
    pub fn pickup(
        &mut self,
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        rules: &LmctfRules,
        flags_touchable: bool,
        can_score: bool,
        flag: &ActorId,
        actor: &ActorId,
    ) -> bool {
        let snapshot = match host.entity(flag) {
            Some(snapshot) => snapshot,
            None => return false,
        };
        if !flags_touchable
            || !lmctf_active(host, states, actor)
            || host.health(actor) <= 0
            || snapshot.solid != "trigger"
        {
            return false;
        }
        let Some(team) = Self::flag_team_of(host, flag) else {
            return false;
        };
        let Some(player_state) = states.get(actor) else {
            return false;
        };
        if host.entity(actor).is_none() {
            return false;
        }
        let name = lmctf_name(host, actor);
        let color = if team == 1 { "red" } else { "blue" };
        let now = host.now();
        if player_state.team == team {
            if Self::at_home(host, flag) {
                if host.inventory_count(actor, "q2:flag") > 0 {
                    self.capture_flag(host, states, rules, can_score, flag, actor, team, now);
                }
            } else {
                Self::sound(
                    host,
                    flag,
                    if team == 1 {
                        "ctf/r_returned.wav"
                    } else {
                        "ctf/b_returned.wav"
                    },
                    WAVE_VOLUME,
                );
                if let Some(state) = states.get_mut(actor) {
                    lmctf_stat(can_score, state, "returns", 1);
                }
                lmctf_score(host, states, can_score, actor, 1, "F Return", None);
                if let Some(state) = states.get_mut(actor) {
                    state.return_flag_time = now;
                }
                self.announce(
                    host,
                    states,
                    team,
                    &format!("{} returned your flag!\n", name),
                    &format!("{} returned the {} flag.\n", name, color),
                );
                let others: Vec<ActorId> = states.keys().cloned().collect();
                for other in others {
                    if other == *actor {
                        continue;
                    }
                    let helps = states
                        .get(&other)
                        .map(|s| s.team == team && now < s.kill_carrier_time + ASSIST_KILL_WINDOW)
                        .unwrap_or(false);
                    if !helps {
                        continue;
                    }
                    let other_name = lmctf_name(host, &other);
                    lmctf_print(
                        host,
                        &format!(
                            "{} helped {} return the {} flag.\n",
                            other_name, name, color
                        ),
                        None,
                    );
                    lmctf_score(host, states, can_score, &other, 1, "F Return Assist", None);
                    if let Some(member) = states.get_mut(&other) {
                        lmctf_stat(can_score, member, "assists", 1);
                        member.kill_carrier_time = 0.0;
                    }
                }
                Self::reset(host, Some(flag), None);
            }
            return false;
        }
        if (rules.ref_flags & team) != 0 {
            return false;
        }
        let effects = host.entity(actor).map(|s| s.effects).unwrap_or(0);
        // `lmctf60/p_view.c:758-804`: Red flag sets `EF_FLAG1` (`0x40000`), Blue flag sets `EF_FLAG2` (`0x80000`).
        host.set_effects(actor, effects | if team == 1 { 0x40000 } else { 0x80000 });
        self.announce(
            host,
            states,
            team,
            &format!("{} stole your flag!\n", name),
            &format!("{} stole the {} flag.\n", name, color),
        );
        if let Some(state) = states.get_mut(actor) {
            lmctf_stat(can_score, state, "flag-taken", 1);
        }
        lmctf_score(host, states, can_score, actor, 0, "F Pickup", None);
        if Self::at_home(host, flag) {
            host.entity_sound(flag, "ctf/flagtk.wav", 0, PICKUP_VOLUME, 1);
            Self::sound(
                host,
                flag,
                if team == 1 {
                    "ctf/r_stolen.wav"
                } else {
                    "ctf/b_stolen.wav"
                },
                WAVE_VOLUME,
            );
        } else if stolen_due(self.last_taken_sound, now) {
            self.last_taken_sound = now;
            // `lmctf60/g_ctffunc.c:1050-1068`: away-from-home steals play locally with `ATTN_NORM` (`1`).
            host.entity_sound(
                flag,
                if team == 1 {
                    "ctf/r_stolen.wav"
                } else {
                    "ctf/b_stolen.wav"
                },
                5,
                WAVE_VOLUME,
                1,
            );
        }
        host.set_owner(flag, Some(actor));
        host.set_visible(flag, false);
        host.set_solid(flag, "none");
        host.show(flag);
        host.schedule(flag, 0.1, "lmctf:ctf_flagwave");
        let flag_model = host.entity(flag).map(|s| s.model).unwrap_or_default();
        host.set_model3(actor, &flag_model);
        host.show(actor);
        host.inventory_configure(actor, "q2:flag", 0, FLAG_CAPACITY);
        host.inventory_give(actor, "q2:flag", 1);
        host.pickup_emit(
            actor,
            "q2:flag",
            "Enemy Flag",
            if team == 2 { "a_blueflag" } else { "a_redflag" },
        );
        host.entity_sound(actor, "misc/am_pkup.wav", 3, 1.0, 1);
        true
    }

    /// `captureFlag`: scoring, assists, team bonus and the reset.
    fn capture_flag(
        &mut self,
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        rules: &LmctfRules,
        can_score: bool,
        home: &ActorId,
        player: &ActorId,
        team: i32,
        now: f64,
    ) {
        let enemy_team = if team == 1 { 2 } else { 1 };
        let Some(enemy) = self.flag(host, enemy_team) else {
            return;
        };
        let name = lmctf_name(host, player);
        let color = if team == 1 { "blue" } else { "red" };
        self.announce(
            host,
            states,
            enemy_team,
            &format!("{} captured your flag!\n", name),
            &format!("{} captured the {} flag.\n", name, color),
        );
        let actors: Vec<ActorId> = states.keys().cloned().collect();
        for actor in actors {
            if states.get(&actor).map(|s| s.team) != Some(team) {
                continue;
            }
            let actor_name = lmctf_name(host, &actor);
            let assists = [
                (
                    0usize,
                    ASSIST_KILL_WINDOW,
                    "FC Frag Assist",
                    "killing the flag carrier",
                ),
                (
                    1usize,
                    ASSIST_RETURN_WINDOW,
                    "F Return Assist",
                    "returning the flag",
                ),
                (
                    2usize,
                    ASSIST_DEFEND_WINDOW,
                    "F Defend Assist",
                    "defending the flag",
                ),
            ];
            for (slot, window, log, reason) in assists {
                let due = states
                    .get(&actor)
                    .map(|state| {
                        let field = match slot {
                            0 => state.kill_carrier_time,
                            1 => state.return_flag_time,
                            _ => state.defend_flag_time,
                        };
                        now < field + window
                    })
                    .unwrap_or(false);
                if !due {
                    continue;
                }
                lmctf_print(
                    host,
                    &format!("{} assisted the capture by {}.\n", actor_name, reason),
                    None,
                );
                lmctf_score(host, states, can_score, &actor, 1, log, None);
                if let Some(member) = states.get_mut(&actor) {
                    lmctf_stat(can_score, member, "assists", 1);
                    match slot {
                        0 => member.kill_carrier_time = 0.0,
                        1 => member.return_flag_time = 0.0,
                        _ => member.defend_flag_time = 0.0,
                    }
                }
            }
        }
        let home_origin = host
            .entity(home)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        host.entity_sound(
            home,
            &format!(
                "ctf/{}score{}.wav",
                if team == 1 { "red" } else { "blue" },
                rules.skin_set + 1
            ),
            5,
            1.0,
            0,
        );
        host.emit_effect("bfg-explosion", home_origin, [0.0, 0.0, 0.0], 0, 0);
        lmctf_score(
            host,
            states,
            can_score,
            player,
            SCORE_CAPTURE,
            "F Capture",
            None,
        );
        if let Some(state) = states.get_mut(player) {
            lmctf_stat(can_score, state, "captures", 1);
        }
        let mut bonus = BONUS_BASE;
        let scaling = (rules.ctf_flags & BONUS_FLAG) != 0;
        if scaling {
            let mut allies = 1i32;
            let mut enemies = 1i32;
            for (actor, state) in states.iter() {
                if lmctf_active(host, states, actor) {
                    if state.team == team {
                        allies += 1;
                    } else if state.team != 0 {
                        enemies += 1;
                    }
                }
            }
            bonus = team_bonus(allies, enemies, true);
        }
        let teammates: Vec<ActorId> = states
            .iter()
            .filter(|(_, state)| state.team == team)
            .map(|(actor, _)| actor.clone())
            .collect();
        for actor in teammates {
            lmctf_score(host, states, can_score, &actor, bonus, "Team Score", None);
        }
        let enemy_owner = host.entity(&enemy).and_then(|s| s.owner);
        Self::reset(host, Some(&enemy), enemy_owner.as_ref());
    }

    /// `hurtCarrier`: remember the last enemy who hurt the carrier.
    pub fn hurt_carrier(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        target: &ActorId,
        attacker: Option<&ActorId>,
    ) {
        if let Some(attacker) = attacker {
            if self_carried(host, states, target) {
                let now = host.now();
                if let Some(state) = states.get_mut(attacker) {
                    state.hit_carrier_time = now;
                }
            }
        }
    }

    /// `frag`: flag/carrier defense bonuses.
    pub fn frag(
        &self,
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        can_score: bool,
        victim: &ActorId,
        attacker: &ActorId,
    ) {
        let (source_team, target_team, target_hit) = {
            let source = match states.get(attacker) {
                Some(state) => state,
                None => return,
            };
            let target = match states.get(victim) {
                Some(state) => state,
                None => return,
            };
            (source.team, target.team, target.hit_carrier_time)
        };
        if source_team == 0 || target_team == 0 || source_team == target_team || attacker == victim
        {
            return;
        }
        let now = host.now();
        let color = if source_team == 1 { "red" } else { "blue" };
        let attacker_name = lmctf_name(host, attacker);
        fn near(
            host: &impl Q2MpHost,
            victim: &ActorId,
            attacker: &ActorId,
            origin: [f64; 3],
            radius: f64,
        ) -> bool {
            let victim_origin = host
                .entity(victim)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let attacker_origin = host
                .entity(attacker)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            defense_near(vlen(vsub(attacker_origin, origin)), radius)
                || defense_near(vlen(vsub(victim_origin, origin)), radius)
        }
        let own = self.flag(host, source_team);
        let enemy = self.flag(host, target_team);
        if let Some(own_flag) = own.as_ref() {
            let owner_active = match host.entity(own_flag).and_then(|s| s.owner) {
                None => false,
                Some(owner) => lmctf_active(host, states, &owner),
            };
            let owner = host.entity(own_flag).and_then(|s| s.owner);
            if owner.is_none() || !owner_active {
                if Self::at_home(host, own_flag) {
                    let origin = host
                        .entity(own_flag)
                        .map(|s| s.origin)
                        .unwrap_or([0.0, 0.0, 0.0]);
                    if near(host, victim, attacker, origin, DEF_FLAG_RADIUS) {
                        lmctf_score(
                            host,
                            states,
                            can_score,
                            attacker,
                            POINTS_FLAG_DEF,
                            "F Def",
                            None,
                        );
                        if let Some(state) = states.get_mut(attacker) {
                            lmctf_stat(can_score, state, "defense-flag", 1);
                            state.defend_flag_time = now;
                        }
                        lmctf_print(
                            host,
                            &format!("{} defends the {} flag.\n", attacker_name, color),
                            None,
                        );
                    }
                } else {
                    let pos1 = host
                        .entity(own_flag)
                        .map(|s| s.pos1)
                        .unwrap_or([0.0, 0.0, 0.0]);
                    if near(host, victim, attacker, pos1, DEF_BASE_RADIUS) {
                        lmctf_score(
                            host,
                            states,
                            can_score,
                            attacker,
                            POINTS_BASE_DEF,
                            "F Base Def",
                            None,
                        );
                        if let Some(state) = states.get_mut(attacker) {
                            lmctf_stat(can_score, state, "defense-base", 1);
                        }
                        lmctf_print(
                            host,
                            &format!("{} defends the {} base.\n", attacker_name, color),
                            None,
                        );
                    }
                    let origin = host
                        .entity(own_flag)
                        .map(|s| s.origin)
                        .unwrap_or([0.0, 0.0, 0.0]);
                    if near(host, victim, attacker, origin, DEF_FLAG_BODY_RADIUS) {
                        if let Some(state) = states.get_mut(attacker) {
                            state.defend_flag_time = now;
                        }
                    }
                }
                if let Some(enemy_flag) = enemy.as_ref() {
                    let carrier = host.entity(enemy_flag).and_then(|s| s.owner);
                    if let Some(carrier_id) = carrier.as_ref() {
                        if carrier_id != attacker && lmctf_active(host, states, carrier_id) {
                            if now < target_hit + DEF_AGGRESSION_WINDOW {
                                lmctf_score(
                                    host,
                                    states,
                                    can_score,
                                    attacker,
                                    POINTS_CARRIER_AGGRO,
                                    "FC Def",
                                    None,
                                );
                                if let Some(state) = states.get_mut(attacker) {
                                    lmctf_stat(can_score, state, "defense-carrier", 1);
                                }
                                lmctf_print(host, &format!("{} defends the {} flag carrier from an aggressive enemy.\n", attacker_name, color), None);
                            } else if near(
                                host,
                                victim,
                                attacker,
                                host.entity(carrier_id)
                                    .map(|s| s.origin)
                                    .unwrap_or([0.0, 0.0, 0.0]),
                                DEF_CARRIER_RADIUS,
                            ) {
                                lmctf_score(
                                    host,
                                    states,
                                    can_score,
                                    attacker,
                                    POINTS_CARRIER_NEAR,
                                    "FC Def",
                                    None,
                                );
                                if let Some(state) = states.get_mut(attacker) {
                                    lmctf_stat(can_score, state, "defense-carrier", 1);
                                }
                                lmctf_print(
                                    host,
                                    &format!(
                                        "{} defends the {} flag carrier.\n",
                                        attacker_name, color
                                    ),
                                    None,
                                );
                            }
                        }
                    }
                }
            }
        }
        if self_carried(host, states, victim) {
            lmctf_score(
                host,
                states,
                can_score,
                attacker,
                POINTS_CARRIER_FRAG,
                "FC Frag",
                None,
            );
            if let Some(state) = states.get_mut(attacker) {
                lmctf_stat(can_score, state, "offense-carrier", 1);
                state.kill_carrier_time = now;
            }
            lmctf_print(
                host,
                &format!("{} killed the enemy flag carrier.\n", attacker_name),
                None,
            );
        }
    }
}

fn self_carried(
    host: &impl Q2MpHost,
    states: &HashMap<ActorId, LmctfPlayerState>,
    actor: &ActorId,
) -> bool {
    let team = match states.get(actor) {
        Some(state) => state.team,
        None => return false,
    };
    team != 0 && host.inventory_count(actor, "q2:flag") > 0
}
