// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF runes + CTF flag kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/runes.ts`, `types.ts`, and
//! `src/content/q2/multiplayer/ctf/flags.ts`. Runtime wiring stays host-bound.

/// One LMCTF rune definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuneDef {
    pub kind: &'static str,
    pub bit: i32,
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
}

/// The five LMCTF runes.
pub const LMCTF_RUNES: &[RuneDef] = &[
    RuneDef {
        kind: "damage",
        bit: 1,
        classname: "damage_rune",
        item: "q2:damage_rune",
        model: "models/ctf/damage/tris.md2",
        icon: "a_strength",
        name: "Damage Artifact",
    },
    RuneDef {
        kind: "haste",
        bit: 4,
        classname: "haste_rune",
        item: "q2:haste_rune",
        model: "models/ctf/haste/tris.md2",
        icon: "a_haste",
        name: "Haste Artifact",
    },
    RuneDef {
        kind: "resist",
        bit: 2,
        classname: "resist_rune",
        item: "q2:resist_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "a_resist",
        name: "Resist Artifact",
    },
    RuneDef {
        kind: "regen",
        bit: 8,
        classname: "regen_rune",
        item: "q2:regen_rune",
        model: "models/ctf/regen/tris.md2",
        icon: "a_regen",
        name: "Regen Artifact",
    },
    RuneDef {
        kind: "vampire",
        bit: 16,
        classname: "vampire_rune",
        item: "q2:vampire_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "k_redkey",
        name: "Vampire Artifact",
    },
];

/// Looks up a rune definition by classname.
pub fn rune_definition(classname: &str) -> Option<&'static RuneDef> {
    LMCTF_RUNES.iter().find(|r| r.classname == classname)
}

/// Rune bounds (min/max).
pub const RUNE_BOUNDS: ([f64; 3], [f64; 3]) = ([-15.0, -15.0, -15.0], [15.0, 15.0, 15.0]);
/// Rune spawn point pick: random index clamped to [0, 20] - 1.
pub fn rune_spot_index(random: f64, spots: usize) -> usize {
    let pick = (random * spots as f64).trunc().clamp(0.0, 20.0) as usize;
    pick.saturating_sub(1)
}
/// Rune animation frames: 0..=1 forward, 5..=15 backward.
pub fn rune_forward(frame: i32, forward: bool) -> Option<bool> {
    if forward && frame >= 5 {
        Some(false)
    } else if !forward && frame <= 0 {
        Some(true)
    } else {
        None
    }
}
/// CTF flag teams by classname: red/blue flags, else None.
pub fn ctf_flag_team(classname: &str) -> Option<&'static str> {
    match classname {
        "item_flag_team1" => Some("red"),
        "item_flag_team2" => Some("blue"),
        _ => None,
    }
}
/// CTF flag team color names.
pub fn ctf_team_name(team: &str) -> &'static str {
    match team {
        "red" => "Red",
        "blue" => "Blue",
        _ => "Unknown",
    }
}

// ---------------------------------------------------------------------------
// Live layer (`LmctfRunes` in `runes.ts`): rune entity/inventory/sound
// orchestration over the spot/frame kernels above, driven through the
// shared [`Q2MpHost`] seam.
// ---------------------------------------------------------------------------

use crate::q2_lmctf_types::{LmctfPlayerState, LmctfRules};
use crate::q2_mp_ctf::{vadd, vlen, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Health-spot preference order (`randomSpot`).
pub const HEALTH_SPOTS: [&str; 3] = ["item_health_small", "item_health_large", "item_health"];

fn fround(x: f64) -> f64 {
    (x as f32) as f64
}

/// `LmctfRunes` live class (`runes.ts`).
#[derive(Clone, Debug)]
pub struct LmctfRunes {
    forward: bool,
}

impl Default for LmctfRunes {
    fn default() -> Self {
        Self { forward: true }
    }
}

impl LmctfRunes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn think_callbacks() -> [&'static str; 2] {
        ["lmctf:Rune_Think", "lmctf:Drop_Rune_Think"]
    }
    pub fn touch_callbacks() -> [&'static str; 2] {
        ["lmctf:Rune_Touch", "lmctf:Rune_DropTouch"]
    }

    fn definition_of(host: &impl Q2MpHost, entity: &ActorId) -> Option<&'static RuneDef> {
        let classname = host.entity(entity)?.classname;
        rune_definition(&classname)
    }

    /// Held rune kind for an actor (None = no rune).
    pub fn held(
        host: &impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
    ) -> Option<&'static str> {
        let rune = states.get(actor)?.rune.clone()?;
        Self::definition_of(host, &rune).map(|def| def.kind)
    }

    /// `randomSpot`: first non-empty health-spot kind, random pick.
    fn random_spot(host: &mut impl Q2MpHost) -> Option<ActorId> {
        for classname in HEALTH_SPOTS {
            let spots = host.find_classname(classname);
            if !spots.is_empty() {
                let index = rune_spot_index(host.random(), spots.len());
                return spots.get(index).cloned();
            }
        }
        None
    }

    /// `farthestSpot`: health spot farthest from every spawned rune.
    fn farthest_spot(host: &mut impl Q2MpHost) -> Option<ActorId> {
        let health = host.find_classname("item_health");
        if health.is_empty() {
            return Self::random_spot(host);
        }
        let mut runes: Vec<ActorId> = Vec::new();
        for def in LMCTF_RUNES {
            runes.extend(host.find_classname(def.classname));
        }
        let mut best: Option<ActorId> = None;
        let mut distance = 0.0;
        for spot in health {
            let spot_origin = host
                .entity(&spot)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let mut nearest = 9999999.0f64;
            for rune in &runes {
                let origin = host
                    .entity(rune)
                    .map(|s| s.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                nearest = nearest.min(vlen(vsub(spot_origin, origin)));
            }
            if nearest > distance {
                best = Some(spot);
                distance = nearest;
            }
        }
        best.or_else(|| Self::random_spot(host))
    }

    fn visible(host: &mut impl Q2MpHost, entity: &ActorId) {
        let def = Self::definition_of(host, entity).copied();
        let model = def.map(|d| d.model).unwrap_or("");
        host.set_visible(entity, true);
        let server_flags = host.entity(entity).map(|s| s.server_flags).unwrap_or(0);
        host.set_server_flags(entity, server_flags & !1);
        host.set_spawnflags(entity, 0x10000);
        // `lmctf60/g_items.c:1344-1345,2414-2523`: all runes have `EF_ROTATE` (`0x8`)
        // and `RF_GLOW` (`0x20`), preserving vampire's `EF_ANIM01` (`0x400`) + `RF_SHELL_RED` (`1024`).
        let mut effects = host.entity(entity).map(|s| s.effects).unwrap_or(0) | 0x8;
        let mut render = host.entity(entity).map(|s| s.render_flags).unwrap_or(0) | 0x20;
        if def.is_some_and(|d| d.kind == "vampire") {
            effects |= 0x400;
            render |= 1024;
        }
        host.set_effects(entity, effects);
        host.set_render_flags(entity, render);
        if !model.is_empty() {
            host.set_model(entity, model);
        }
        host.set_motion(entity, "toss");
        host.set_solid(entity, "trigger");
        host.show(entity);
    }

    /// `toss`: pop a rune into the world (also used at spawn).
    fn toss(host: &mut impl Q2MpHost, entity: &ActorId) {
        Self::visible(host, entity);
        host.set_touch(entity, Some("lmctf:Rune_Touch"));
        let origin = host
            .entity(entity)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let destination = vadd(origin, [0.0, 0.0, 48.0]);
        let owner = host.entity(entity).and_then(|s| s.owner);
        host.set_owner(entity, None);
        let velocity = [
            -2000.0 + host.random() * 4000.0,
            -2000.0 + host.random() * 4000.0,
            800.0 + host.random() * 200.0,
        ];
        let trace = host.trace(origin, destination, owner.as_ref(), 3);
        let end = if trace.fraction < 1.0 || trace.all_solid {
            origin
        } else {
            destination
        };
        host.move_entity(entity, end, velocity, RUNE_BOUNDS.0, RUNE_BOUNDS.1);
        host.set_timestamp(entity, host.now());
        host.schedule(entity, 0.1, "lmctf:Rune_Think");
    }

    /// `spawn`: model/count/effects, then the initial toss.
    pub fn spawn(host: &mut impl Q2MpHost, entity: &ActorId) -> bool {
        let Some(def) = Self::definition_of(host, entity).copied() else {
            return false;
        };
        host.set_model(entity, def.model);
        host.set_count(entity, def.bit);
        let mut effects = host.entity(entity).map(|s| s.effects).unwrap_or(0) | 0x8;
        let mut render = host.entity(entity).map(|s| s.render_flags).unwrap_or(0) | 0x20;
        if def.kind == "vampire" {
            effects |= 0x400;
            render |= 1024;
        }
        host.set_effects(entity, effects);
        host.set_render_flags(entity, render);
        Self::toss(host, entity);
        true
    }

    /// `postSpawn`: one rune per enabled bit at the farthest health spot.
    pub fn post_spawn(host: &mut impl Q2MpHost, rules: &LmctfRules, red_flag: Option<&ActorId>) {
        for def in LMCTF_RUNES {
            if (rules.runes & def.bit) == 0 {
                continue;
            }
            let spot = Self::farthest_spot(host).or_else(|| red_flag.cloned());
            let Some(spot_id) = spot else {
                continue;
            };
            let rune = host.create(def.classname);
            let origin = host
                .entity(&spot_id)
                .map(|s| s.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            host.set_origin(&rune, origin);
            Self::spawn(host, &rune);
        }
    }

    /// `Rune_Think`: animation frames + 30s reposition.
    pub fn think(
        &mut self,
        host: &mut impl Q2MpHost,
        entity: &ActorId,
        red_flag: Option<&ActorId>,
    ) {
        if let Some(snapshot) = host.entity(entity) {
            if snapshot.solid != "none" {
                let kind = Self::definition_of(host, entity)
                    .map(|d| d.kind)
                    .unwrap_or("");
                let frame = snapshot.frame;
                let next = match kind {
                    "damage" => {
                        let advanced = frame + if self.forward { 1 } else { -1 };
                        if advanced >= 5 {
                            self.forward = false;
                        } else if advanced <= 0 {
                            self.forward = true;
                        }
                        advanced
                    }
                    "haste" => {
                        if (1..=15).contains(&frame) {
                            frame + 1
                        } else {
                            5
                        }
                    }
                    "regen" => (frame + 1) % 14,
                    _ => (frame + 1) % 15,
                };
                host.set_frame(entity, next);
            }
        }
        host.show(entity);
        host.schedule(entity, 0.1, "lmctf:Rune_Think");
        let timestamp = host.entity(entity).map(|s| s.timestamp).unwrap_or(0.0);
        if timestamp + 30.0 < host.now() {
            let spot = Self::random_spot(host).or_else(|| red_flag.cloned());
            if let Some(spot_id) = spot {
                let origin = host
                    .entity(&spot_id)
                    .map(|s| s.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                host.set_origin(entity, origin);
                Self::toss(host, entity);
            }
            host.set_timestamp(entity, host.now());
        }
    }

    /// `Rune_Touch` / `Rune_DropTouch` dispatch.
    pub fn touch(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        entity: &ActorId,
        picker: &ActorId,
        dropped_touch: bool,
    ) -> bool {
        if dropped_touch {
            if let Some(snapshot) = host.entity(entity) {
                if snapshot.owner.as_ref() == Some(picker) {
                    return false;
                }
            }
        }
        Self::pickup(host, states, entity, picker)
    }

    /// `Drop_Rune_Think`: the tossed rune becomes touchable.
    pub fn dropped_think(host: &mut impl Q2MpHost, entity: &ActorId) {
        host.set_owner(entity, None);
        host.set_touch(entity, Some("lmctf:Rune_Touch"));
        host.schedule(entity, 0.1, "lmctf:Rune_Think");
    }

    /// `pickup`: claim a rune (one at a time).
    pub fn pickup(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        entity: &ActorId,
        actor: &ActorId,
    ) -> bool {
        let snapshot = match host.entity(entity) {
            Some(snapshot) => snapshot,
            None => return false,
        };
        if states.get(actor).is_none()
            || host.entity(actor).is_none()
            || host.player_spectator(actor)
            || host.health(actor) <= 0
            || snapshot.solid != "trigger"
        {
            return false;
        }
        if states.get(actor).and_then(|s| s.rune.clone()).is_some() {
            host.set_touch(entity, Some("lmctf:Rune_Touch"));
            host.schedule(entity, 0.1, "lmctf:Rune_Think");
            return false;
        }
        let def = match Self::definition_of(host, entity) {
            Some(def) => *def,
            None => return false,
        };
        host.inventory_configure(actor, def.item, 0, 1);
        host.inventory_give(actor, def.item, 1);
        if let Some(state) = states.get_mut(actor) {
            state.rune = Some(entity.clone());
        }
        host.set_owner(entity, Some(actor));
        host.set_visible(entity, false);
        let server_flags = host.entity(entity).map(|s| s.server_flags).unwrap_or(0);
        host.set_server_flags(entity, server_flags | 1);
        host.cancel(entity);
        host.set_solid(entity, "none");
        host.set_motion(entity, "stationary");
        host.set_velocity(entity, [0.0, 0.0, 0.0]);
        host.show(entity);
        host.entity_sound(entity, "misc/power1.wav", 3, 1.0, 1);
        host.entity_sound(actor, "items/pkup.wav", 3, 1.0, 1);
        host.pickup_emit(actor, def.item, def.name, def.icon);
        true
    }

    /// `drop`: toss the held rune (source random draws fire first).
    pub fn drop(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
    ) -> bool {
        let rune = match states.get(actor).and_then(|s| s.rune.clone()) {
            Some(rune) => rune,
            None => return false,
        };
        if host.entity(actor).is_none() || host.entity(&rune).is_none() {
            return false;
        }
        let def = match Self::definition_of(host, &rune) {
            Some(def) => *def,
            None => return false,
        };
        host.inventory_consume(actor, def.item, 1);
        if let Some(state) = states.get_mut(actor) {
            state.rune = None;
        }
        Self::visible(host, &rune);
        host.set_owner(&rune, Some(actor));
        host.set_touch(&rune, Some("lmctf:Rune_DropTouch"));
        // The source computes random velocity before ctf_TossEnt overwrites it.
        let _ = host.random();
        let _ = host.random();
        let _ = host.random();
        let origin_body = host
            .entity(actor)
            .map(|s| s.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let forward = crate::q2_entities::movedir(host.player_view_angles(actor));
        let origin = crate::q2_lmctf_types::toss_origin(origin_body, forward);
        let end = host
            .trace(
                origin_body,
                origin,
                Some(actor),
                crate::q2_lmctf_types::TOSS_MASK,
            )
            .end;
        let velocity = crate::q2_lmctf_types::toss_velocity(forward);
        host.move_entity(&rune, end, velocity, RUNE_BOUNDS.0, RUNE_BOUNDS.1);
        host.set_timestamp(&rune, host.now());
        host.schedule(&rune, 1.0, "lmctf:Drop_Rune_Think");
        host.entity_sound(actor, "misc/power2.wav", 3, 1.0, 1);
        true
    }

    /// `damage`: damage rune multiplies to 1.75x (truncated).
    pub fn damage(held: Option<&str>, amount: f64) -> f64 {
        if held == Some("damage") {
            fround(amount * crate::q2_mp_ctf::RUNE_DAMAGE_MULTIPLIER).trunc()
        } else {
            amount
        }
    }

    /// `afterPowerArmor`: resist rune divides by 1.75 (truncated) with sound.
    pub fn after_power_armor(
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
        take: f64,
    ) -> f64 {
        if Self::held(host, states, actor) != Some("resist") {
            return take;
        }
        host.entity_sound(actor, "ctf/resist.wav", 3, 1.0, 1);
        fround(take / crate::q2_mp_ctf::RUNE_DAMAGE_MULTIPLIER).trunc()
    }

    /// `afterHealth`: vampire rune siphons health.
    pub fn after_health(
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        target: &ActorId,
        attacker: Option<&ActorId>,
        take: f64,
    ) {
        let Some(attacker) = attacker else {
            return;
        };
        if attacker == target
            || take == 0.0
            || Self::held(host, states, attacker) != Some("vampire")
        {
            return;
        }
        let health = host.health(attacker);
        let shift: i64 = if host.is_player(target) {
            1
        } else if host
            .entity(target)
            .map(|s| s.classname == "bodyque")
            .unwrap_or(false)
        {
            2
        } else {
            0
        };
        if shift == 0 {
            return;
        }
        let gain = ((take as i64) >> shift) as i32;
        host.set_health(attacker, health.saturating_add(gain).min(250));
        host.entity_sound(attacker, "brain/brnatck3.wav", 3, 1.0, 1);
    }

    /// `playerFrame`: regen rune heals health/armor on a heart-rate gate.
    pub fn player_frame(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
    ) {
        let held = Self::held(host, states, actor);
        if held != Some("regen") {
            return;
        }
        let health = host.health(actor);
        let max_health = host.entity(actor).map(|s| s.max_health).unwrap_or(100.0) as i32;
        let heart_rate = (health / 5).clamp(5, 25);
        let frame = (host.now() * 10.0).round() as i32;
        let regen_frame = states.get(actor).map(|s| s.regen_frame).unwrap_or(0);
        if frame < regen_frame + heart_rate {
            return;
        }
        if let Some(state) = states.get_mut(actor) {
            state.regen_frame = frame;
        }
        let mut sound = false;
        if health < max_health + 25 {
            let healed = ((health as f64) + fround(heart_rate as f64 / 3.0)).trunc() as i32;
            host.set_health(actor, healed.min(max_health + 25));
            sound = true;
        }
        let (kind, points) = host.armor(actor);
        if kind == "none" || points == 0 {
            host.set_armor_jacket(actor, heart_rate / 4);
            sound = true;
        } else if points < 200 {
            let healed = ((points as f64) + fround(heart_rate as f64 / 3.0)).trunc() as i32;
            host.set_armor_points(actor, healed.min(200));
            sound = true;
        }
        if sound {
            host.entity_sound(actor, "ctf/regen.wav", 3, 1.0, 1);
        }
    }

    /// `weaponFrame`: haste/damage rune weapon sounds. Returns `true` when
    /// the frame must repeat (haste with a live frame).
    pub fn weapon_frame(
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
        firing: bool,
        state_frame: i32,
    ) -> bool {
        match Self::held(host, states, actor) {
            Some("haste") => {
                if firing {
                    host.entity_sound(actor, "player/lava1.wav", 3, 1.0, 1);
                }
                state_frame != 0
            }
            Some("damage") if firing => {
                host.entity_sound(actor, "ctf/strength.wav", 3, 1.0, 1);
                false
            }
            _ => false,
        }
    }
}
