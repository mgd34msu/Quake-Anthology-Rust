// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF tech + scoreboard kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/techs.ts` and `presentation.ts`.
//!
//! The live layer below (`Q2CtfTechs`) mirrors the `Q2CtfTechs` class;
//! inventory/entity wiring stays with the session, while pickup
//! throttle, combat multipliers, regen cadence and spawn selection are
//! exact pure functions over explicit inputs. Registration rows
//! (`TechDefinition`) mirror `register`; the shared item module's
//! pickup-state binding stays host-owned.

/// Tech definitions: (classname, model, icon, name).
pub const TECHS: [(&str, &str, &str, &str); 4] = [
    ("item_tech1", "resistance", "tech1", "Disruptor Shield"),
    ("item_tech2", "strength", "tech2", "Power Amplifier"),
    ("item_tech3", "haste", "tech3", "Time Accel"),
    ("item_tech4", "regeneration", "tech4", "AutoDoc"),
];
/// Tech timeout.
pub const TECH_TIMEOUT: f64 = 60.0;
/// Tech spawn setup delay.
pub const TECH_SETUP_DELAY: f64 = 2.0;
/// Tech setup veto flag.
pub const TECH_SETUP_VETO: i32 = 524288;
/// Tech pickup message throttle.
pub const TECH_MESSAGE_THROTTLE: f64 = 2.0;
/// Tech spawn spot walk cap.
pub const TECH_SPOT_CAP: i32 = 15;
/// Tech spawn spot random range.
pub const TECH_SPOT_RANGE: i32 = 16;
/// Tech spawn flags.
pub const TECH_SPAWNFLAGS: i32 = 0x10000;
/// Tech spawn effect.
pub const TECH_EFFECT: i32 = 1;
/// Tech spawn renders.
pub const TECH_RENDER: i32 = 512;
/// Tech spawn z offset.
pub const TECH_SPAWN_Z: f64 = 16.0;
/// Tech spawn velocity.
pub const TECH_THROW_SPEED: f64 = 100.0;
pub const TECH_THROW_UP: f64 = 300.0;
/// Tech death scatter range.
pub const TECH_SCATTER_RANGE: i32 = 600;
pub const TECH_SCATTER_HALF: i32 = 300;
/// Tech strength multiplier.
pub const STRENGTH_MULTIPLIER: i32 = 2;
/// Tech regen cap.
pub const REGEN_CAP: i32 = 150;
/// Tech regen step.
pub const REGEN_STEP: i32 = 5;
/// Tech regen sound cadence.
pub const REGEN_SOUND_CADENCE: f64 = 1.0;
/// Silencer volume.
pub const SILENCER_VOLUME: f64 = 0.2;
/// Tech sound channel.
pub const TECH_SOUND_CHANNEL: i32 = 2;
/// Tech damage sound throttle.
pub const TECH_SOUND_THROTTLE: f64 = 1.0;
/// Location priorities (classname, priority).
pub const LOCATION_PRIORITIES: [(&str, i32); 25] = [
    ("item_flag_team1", 1),
    ("item_flag_team2", 1),
    ("item_quad", 2),
    ("item_invulnerability", 2),
    ("weapon_bfg", 3),
    ("weapon_railgun", 4),
    ("weapon_rocketlauncher", 4),
    ("weapon_hyperblaster", 4),
    ("weapon_chaingun", 4),
    ("weapon_grenadelauncher", 4),
    ("weapon_machinegun", 4),
    ("weapon_supershotgun", 4),
    ("weapon_shotgun", 4),
    ("item_power_screen", 5),
    ("item_power_shield", 5),
    ("item_armor_body", 6),
    ("item_armor_combat", 6),
    ("item_armor_jacket", 6),
    ("item_silencer", 7),
    ("item_breather", 7),
    ("item_enviro", 7),
    ("item_adrenaline", 7),
    ("item_bandolier", 8),
    ("item_pack", 8),
    ("unused", 0),
];
/// Scoreboard row cap.
pub const SCOREBOARD_ROWS: usize = 16;
/// Scoreboard layout cap.
pub const LAYOUT_CAP: usize = 1000;
/// Scoreboard ping cap.
pub const PING_CAP: i32 = 999;
/// Scoreboard row height.
pub const ROW_HEIGHT: i32 = 8;
/// Scoreboard first row y.
pub const ROW_Y_BASE: i32 = 42;

/// Tech name lookup.
pub fn tech_name(classname: &str) -> Option<&'static str> {
    TECHS
        .iter()
        .find(|(tech, _, _, _)| *tech == classname)
        .map(|(_, _, _, name)| *name)
}

/// Tech spot walk count: min(15, floor(random * 16)).
pub fn spot_walk(random: f64) -> i32 {
    let raw = (random * 16.0).floor() as i32;
    raw.min(TECH_SPOT_CAP)
}

/// Strength damage: doubled damage.
pub fn strength_damage(damage: i32, has_tech: bool) -> i32 {
    if damage != 0 && has_tech {
        damage * STRENGTH_MULTIPLIER
    } else {
        damage
    }
}

/// Resistance damage: truncated half.
pub fn resistance_damage(take: i32, has_tech: bool) -> i32 {
    if take == 0 || !has_tech {
        take
    } else {
        (take as f64 / 2.0).trunc() as i32
    }
}

/// Silencer volume.
pub fn sound_volume(silencer_shots: i32) -> f64 {
    if silencer_shots > 0 {
        SILENCER_VOLUME
    } else {
        1.0
    }
}

/// Regen health: +5 to 150.
pub fn regen_health(health: i32) -> i32 {
    (health + REGEN_STEP).min(REGEN_CAP)
}

/// Regen armor: +5 to 150.
pub fn regen_armor(points: i32) -> i32 {
    (points + REGEN_STEP).min(REGEN_CAP)
}

/// Regen delay after a heal/armor step.
pub fn regen_delay(health_step: bool, armor_step: bool) -> f64 {
    let mut delay = 0.0;
    if health_step {
        delay += 0.5;
    }
    if armor_step {
        delay += 0.5;
    }
    delay
}

/// Location priority lookup.
pub fn location_priority(classname: &str) -> Option<i32> {
    LOCATION_PRIORITIES
        .iter()
        .find(|(tech, _)| *tech == classname)
        .map(|(_, priority)| *priority)
}

/// Scoreboard row sort key: score desc, slot asc.
pub fn row_cmp(a: (i32, i32), b: (i32, i32)) -> std::cmp::Ordering {
    b.0.cmp(&a.0).then(a.1.cmp(&b.1))
}

/// Ping cap.
pub fn capped_ping(ping: i32) -> i32 {
    ping.min(PING_CAP)
}

/// Layout append guard.
pub fn layout_fits(current: usize, text_len: usize) -> bool {
    current + text_len < LAYOUT_CAP
}

/// Team total string: padStart(4) score, padEnd(3) count.
pub fn total_text(total: i32, count: usize) -> String {
    format!("{:>4}/{:<3}", total, count)
}

// ---------------------------------------------------------------------------
// Live layer (`Q2CtfTechs` class).
// ---------------------------------------------------------------------------

/// Tech pickup outcome (`pickup` in `techs.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TechPickup {
    /// Setup/pregame: no pickups.
    BlockedPhase,
    /// Already holding a tech and throttled: no pickup.
    Throttled,
    /// Already holding a tech: center-print and no pickup.
    AlreadyHeld,
    /// Pickup accepted.
    Accepted,
}

/// Tech pickup decision. `held` is whether any tech item is already
/// inventoried; the 2s center-print throttle uses `last_tech_message`.
pub fn tech_pickup(phase_setup: bool, held: bool, last_tech_message: f64, now: f64) -> TechPickup {
    if phase_setup {
        return TechPickup::BlockedPhase;
    }
    if held {
        if now - last_tech_message > TECH_MESSAGE_THROTTLE {
            return TechPickup::AlreadyHeld;
        }
        return TechPickup::Throttled;
    }
    TechPickup::Accepted
}

/// Tech spawn spot selection (`findSpawn`): walk `min(15, floor(rand*16))`
/// steps through deathmatch spots; an empty list yields no spot. Returns
/// the spot index (0 when the walk lands before the first spot).
pub fn tech_spawn_spot(random: f64, spots: usize) -> Option<usize> {
    if spots == 0 {
        return None;
    }
    let steps = spot_walk(random) as usize;
    // `index = index + 1 === spots.length ? -1 : index + 1` from -1, so
    // after `steps` walks index is `(steps % (spots + 1)) - 1`; -1 picks 0.
    let walked = steps % (spots + 1);
    if walked == 0 {
        Some(0)
    } else {
        Some(walked - 1)
    }
}

/// Regen outcome (`regenerate` in `techs.ts`): new regen time, health,
/// armor points, and whether the tech4 hum plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegenOutcome {
    pub regen_time: f64,
    pub tech_sound_time: f64,
    pub health: i32,
    pub armor: i32,
    pub plays_sound: bool,
}

/// Regen decision for `has_regen` holders at `regen_time`.
/// Returns `None` when the regen cooldown has not elapsed.
pub fn tech_regen(
    has_regen: bool,
    regen_time: f64,
    now: f64,
    health: i32,
    armor: i32,
    tech_sound_time: f64,
) -> Option<RegenOutcome> {
    if !has_regen || regen_time >= now {
        return None;
    }
    let mut time = now;
    let mut health = health;
    let mut armor = armor;
    let mut noise = false;
    if health < REGEN_CAP {
        health = regen_health(health);
        time += 0.5;
        noise = true;
    }
    if armor > 0 && armor < REGEN_CAP {
        armor = regen_armor(armor);
        time += 0.5;
        noise = true;
    }
    let plays_sound = noise && tech_sound_time < now;
    Some(RegenOutcome {
        regen_time: time,
        tech_sound_time: if plays_sound {
            now + 1.0
        } else {
            tech_sound_time
        },
        health,
        armor,
        plays_sound,
    })
}

/// Strength/haste sound cadence: `techSoundTime < now` gates and rearms
/// at now + 1. Returns the rearmed time when a sound plays.
pub fn tech_sound_cadence(tech_sound_time: f64, now: f64) -> Option<f64> {
    if tech_sound_time < now {
        Some(now + TECH_SOUND_THROTTLE)
    } else {
        None
    }
}

/// Tech death scatter velocity (`drop` with `dead`):
/// `min(599, floor(random * 600)) - 300` in x/y. `z` keeps the current
/// body velocity.
pub fn tech_scatter(random_x: f64, random_y: f64, current_z: f64) -> [f64; 3] {
    [
        (random_x * TECH_SCATTER_RANGE as f64).floor().min(599.0) - TECH_SCATTER_HALF as f64,
        (random_y * TECH_SCATTER_RANGE as f64).floor().min(599.0) - TECH_SCATTER_HALF as f64,
        current_z,
    ]
}

/// Tech setup veto: deathmatchFlags bit 524288 skips the wave.
pub fn tech_setup_veto(dmflags: i32) -> bool {
    (dmflags & TECH_SETUP_VETO) != 0
}

// ---------------------------------------------------------------------------
// Live layer (`Q2CtfTechs` in `techs.ts`): tech entity/inventory/print
// orchestration over the pickup/regen/scatter kernels above, driven through
// the shared [`Q2MpHost`] seam. Callbacks are host-registered names; the
// `TechThink`/`SpawnTechs` thinks reschedule through the host seam.
// ---------------------------------------------------------------------------

use crate::q2_ctf::{MatchPhase, Q2CtfMatchState, Q2CtfPlayerState};
use crate::q2_mp_ctf::{vadd, vscale, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Full tech model path (`register`: `models/ctf/{model}/tris.md2`).
pub fn tech_model(classname: &str) -> Option<&'static str> {
    TECHS.iter().find(|(tech, _, _, _)| *tech == classname).map(
        |(_, model, _, _)| match *model {
            "resistance" => "models/ctf/resistance/tris.md2",
            "strength" => "models/ctf/strength/tris.md2",
            "haste" => "models/ctf/haste/tris.md2",
            _ => "models/ctf/regeneration/tris.md2",
        },
    )
}

/// Tech display name (`register` name).
pub fn tech_display_name(classname: &str) -> Option<&'static str> {
    tech_name(classname)
}

/// Tech icon (`register` icon).
pub fn tech_icon(classname: &str) -> Option<&'static str> {
    TECHS
        .iter()
        .find(|(tech, _, _, _)| *tech == classname)
        .map(|(_, _, icon, _)| *icon)
}

/// Tech inventory item (`q2:item_tech{ordinal}`).
pub fn tech_item(classname: &str) -> Option<&'static str> {
    match classname {
        "item_tech1" => Some("q2:item_tech1"),
        "item_tech2" => Some("q2:item_tech2"),
        "item_tech3" => Some("q2:item_tech3"),
        "item_tech4" => Some("q2:item_tech4"),
        _ => None,
    }
}

/// Tech ordinal 1..=4 by classname.
pub fn tech_ordinal(classname: &str) -> Option<i32> {
    TECHS
        .iter()
        .position(|(tech, _, _, _)| *tech == classname)
        .map(|index| index as i32 + 1)
}

/// Tech pickup sound (`register` sound).
pub const TECH_PICKUP_SOUND: &str = "items/pkup.wav";
/// Tech item kind (`register` kind).
pub const TECH_KIND: &str = "custom";
/// Tech console-give policy (`register` consoleGive).
pub const TECH_CONSOLE_GIVE: &str = "individual-only";
/// Tech item respawn (`register` respawn).
pub const TECH_RESPAWN: i32 = 0;
/// Tech inventory capacity (`register` capacity).
pub const TECH_CAPACITY: i32 = 1;
/// Tech pickup quantity (`register` quantity).
pub const TECH_QUANTITY: i32 = 0;

/// Tech item definition (`register` row: `Q2ItemDefinition` custom
/// variant; `pickup` is [`Q2CtfTechs::pickup`], `use` is null).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TechDefinition {
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub sound: &'static str,
    pub kind: &'static str,
    pub console_give: &'static str,
    pub rotate: bool,
    pub respawn: i32,
    pub capacity: i32,
    pub quantity: i32,
    pub coop_stay: bool,
    pub droppable: bool,
    pub has_use: bool,
}

/// Every tech item definition in `register` order.
pub fn tech_definitions() -> [TechDefinition; 4] {
    TECHS.map(|(classname, _, icon, name)| TechDefinition {
        classname,
        item: tech_item(classname).unwrap_or(""),
        model: tech_model(classname).unwrap_or(""),
        icon,
        name,
        sound: TECH_PICKUP_SOUND,
        kind: TECH_KIND,
        console_give: TECH_CONSOLE_GIVE,
        rotate: true,
        respawn: TECH_RESPAWN,
        capacity: TECH_CAPACITY,
        quantity: TECH_QUANTITY,
        coop_stay: false,
        droppable: true,
        has_use: false,
    })
}

/// Tech item definition for a classname (`None` for non-techs).
pub fn tech_definition(classname: &str) -> Option<TechDefinition> {
    tech_definitions()
        .into_iter()
        .find(|definition| definition.classname == classname)
}

/// `register` guard: duplicates and unknown classnames fail closed.
pub fn register_tech(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 item already registered: {classname}"));
    }
    if tech_definition(classname).is_none() {
        return Err(format!("Unregistered CTF tech {classname}"));
    }
    Ok(())
}

/// `Q2CtfTechs` live class (`techs.ts`). Stateless; session state travels in
/// `states` passed by the `Q2Ctf` orchestrator.
pub struct Q2CtfTechs;

impl Q2CtfTechs {
    /// Registered tech classnames.
    pub fn registered_classnames() -> [&'static str; 4] {
        ["item_tech1", "item_tech2", "item_tech3", "item_tech4"]
    }

    /// Item registration rows (`register`).
    pub fn definitions() -> [TechDefinition; 4] {
        tech_definitions()
    }

    /// Callback names (`callbacks`: tech think family).
    pub fn think_callbacks() -> [&'static str; 2] {
        ["TechThink", "SpawnTechs"]
    }

    /// `spawn`: shared item spawn for a tech body (custom kind, so the
    /// instagib and no-item deathmatch filters never remove it): model
    /// default, rotate effect, render 512, drop-to-floor in two frames.
    /// The pickup-state binding stays with the host item authority.
    pub fn spawn(host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        let Some(definition) = tech_definition(&snapshot.classname) else {
            return false;
        };
        if snapshot.model.is_empty() {
            host.set_model(actor, definition.model);
        }
        host.set_effects(actor, snapshot.effects | TECH_EFFECT);
        host.set_render_flags(actor, snapshot.render_flags | TECH_RENDER);
        host.schedule(actor, host.frame_seconds() * 2.0, crate::q2_base_items::THINK_DROP_TO_FLOOR);
        true
    }

    fn has(host: &impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId, ordinal: i32) -> bool {
        states.contains_key(actor)
            && host.inventory_count(actor, &format!("q2:item_tech{ordinal}")) > 0
    }

    /// `pickup`: setup/pregame blocks; one-tech-at-a-time with a 2s throttle.
    pub fn pickup(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, Q2CtfPlayerState>,
        match_state: &Q2CtfMatchState,
        tech: &ActorId,
        player: &ActorId,
    ) -> bool {
        let setup = match_state.phase == MatchPhase::Setup || match_state.phase == MatchPhase::Pregame;
        let held = TECHS.iter().any(|(classname, _, _, _)| {
            host.inventory_count(player, &format!("q2:{classname}")) > 0
        });
        let now = host.now();
        // TS resolves the admitted player state (`ctfPlayer`) here and
        // throws without one; fail closed with no pickup instead.
        let Some(last_message) = states.get(player).map(|s| s.last_tech_message) else {
            return false;
        };
        match tech_pickup(setup, held, last_message, now) {
            TechPickup::Accepted => {}
            TechPickup::BlockedPhase | TechPickup::Throttled => return false,
            TechPickup::AlreadyHeld => {
                if let Some(state) = states.get_mut(player) {
                    state.last_tech_message = now;
                }
                host.centerprint(player, "You already have a TECH powerup.");
                return false;
            }
        }
        let classname = host.entity(tech).map(|s| s.classname).unwrap_or_default();
        host.inventory_give(player, &format!("q2:{classname}"), 1);
        if let Some(state) = states.get_mut(player) {
            state.regen_time = now;
        }
        true
    }

    /// `findSpawn`: walk through deathmatch spots by the source RNG.
    fn find_spawn(host: &mut impl Q2MpHost) -> Option<ActorId> {
        let spots = host.find_classname("info_player_deathmatch");
        if spots.is_empty() {
            return None;
        }
        let random = host.random();
        let index = tech_spawn_spot(random, spots.len())?;
        spots.get(index).cloned()
    }

    /// `create`: toss a fresh tech from a deathmatch spot. The shared
    /// item spawn runs first in TS (unregistered classnames throw); its
    /// drop-to-floor think is then superseded by the `TechThink`
    /// schedule below, so only the model default carries over here.
    fn create(host: &mut impl Q2MpHost, classname: &str, spot: &ActorId) {
        let entity = host.create(classname);
        let Some(model) = tech_model(classname) else {
            host.diagnostic(format!("Unregistered CTF tech {classname}"));
            host.remove(&entity);
            return;
        };
        host.set_model(&entity, model);
        host.set_spawnflags(&entity, TECH_SPAWNFLAGS);
        host.set_effects(&entity, TECH_EFFECT);
        host.set_render_flags(&entity, TECH_RENDER);
        host.set_owner(&entity, Some(&entity.clone()));
        host.set_touch(&entity, Some("Touch_Item"));
        let yaw = (host.random() * 360.0).min(359.0).floor();
        let forward = crate::q2_entities::movedir([0.0, yaw, 0.0]);
        let velocity = vscale(forward, TECH_THROW_SPEED);
        let spot_origin = host.entity(spot).map(|s| s.origin).unwrap_or([0.0, 0.0, 0.0]);
        let origin = vadd(spot_origin, [0.0, 0.0, TECH_SPAWN_Z]);
        host.move_entity(&entity, origin, [velocity[0], velocity[1], 300.0], [-15.0, -15.0, -15.0], [15.0, 15.0, 15.0]);
        host.set_solid(&entity, "trigger");
        host.set_motion(&entity, "toss");
        host.schedule(&entity, TECH_TIMEOUT, "TechThink");
        host.show(&entity);
    }

    /// `TechThink`: respawn the tech from the think entity's classname.
    pub fn think(host: &mut impl Q2MpHost, actor: &ActorId) {
        let classname = host.entity(actor).map(|s| s.classname).unwrap_or_default();
        match Self::find_spawn(host) {
            Some(spot) => {
                Self::create(host, &classname, &spot);
                host.remove(actor);
            }
            None => host.schedule(actor, TECH_TIMEOUT, "TechThink"),
        }
    }

    /// `SpawnTechs`: one fresh tech per definition.
    pub fn spawn_techs(host: &mut impl Q2MpHost, actor: &ActorId) {
        Self::spawn_all(host);
        host.remove(actor);
    }

    fn spawn_all(host: &mut impl Q2MpHost) {
        for (classname, _, _, _) in TECHS {
            if let Some(spot) = Self::find_spawn(host) {
                Self::create(host, classname, &spot);
            }
        }
    }

    /// `setup`: schedule the wave unless the veto flag is set.
    pub fn setup(host: &mut impl Q2MpHost) {
        if tech_setup_veto(host.deathmatch_flags()) {
            return;
        }
        let wave = host.create("ctf_tech_spawn");
        host.schedule(&wave, TECH_SETUP_DELAY, "SpawnTechs");
    }

    /// `reset`: remove all tech bodies and respawn the wave.
    pub fn reset(host: &mut impl Q2MpHost) {
        for (classname, _, _, _) in TECHS {
            for id in host.find_classname(classname) {
                host.remove(&id);
            }
        }
        Self::spawn_all(host);
    }

    /// `respawn`: recreate from a fresh spot (removes the old actor either way).
    pub fn respawn(host: &mut impl Q2MpHost, actor: &ActorId) {
        let classname = host.entity(actor).map(|s| s.classname).unwrap_or_default();
        if let Some(spot) = Self::find_spawn(host) {
            Self::create(host, &classname, &spot);
        }
        host.remove(actor);
    }

    /// `drop`: drop every held tech (death scatters the velocity).
    pub fn drop(host: &mut impl Q2MpHost, player: &ActorId, dead: bool) {
        for (classname, _, _, _) in TECHS {
            let item = format!("q2:{classname}");
            let count = host.inventory_count(player, &item);
            if count == 0 {
                continue;
            }
            let Some(dropped) = host.drop_item(player, &item, false) else { continue; };
            if dead {
                host.set_owner(&dropped, None);
                let z = host.entity(&dropped).map(|s| s.velocity[2]).unwrap_or(0.0);
                let velocity = tech_scatter(host.random(), host.random(), z);
                host.set_velocity(&dropped, velocity);
            }
            host.schedule(&dropped, TECH_TIMEOUT, "TechThink");
            host.inventory_consume(player, &item, count);
        }
    }

    fn sound(host: &mut impl Q2MpHost, actor: &ActorId, name: &str) {
        let volume = sound_volume(host.silencer_shots(actor));
        let origin = host.entity(actor).map(|s| s.origin).unwrap_or([0.0, 0.0, 0.0]);
        host.sound_at(actor, origin, &format!("ctf/{name}.wav"), TECH_SOUND_CHANNEL, volume, 1, false);
    }

    /// `strength`: doubled outgoing damage.
    pub fn strength(host: &impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId, damage: i32) -> i32 {
        strength_damage(damage, Self::has(host, states, actor, 2))
    }

    /// `strength` with the TS nullable-actor signature: world damage
    /// (no attacker) passes through unchanged.
    pub fn strength_opt(host: &impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: Option<&ActorId>, damage: i32) -> i32 {
        match actor {
            Some(actor) => Self::strength(host, states, actor, damage),
            None => damage,
        }
    }

    /// Held tech classname (`ctfTech` in `presentation.ts`): first
    /// nonzero tech inventory in table order (inventory-only).
    pub fn held_tech(host: &impl Q2MpHost, actor: &ActorId) -> Option<&'static str> {
        TECHS
            .iter()
            .find(|(classname, _, _, _)| host.inventory_count(actor, &format!("q2:{classname}")) != 0)
            .map(|(classname, _, _, _)| *classname)
    }

    /// `resistance`: halved incoming damage with the tech1 hum (the hum
    /// only plays when the actor still has a body).
    pub fn resistance(host: &mut impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId, take: i32) -> i32 {
        let held = Self::has(host, states, actor, 1);
        if take != 0 && held && host.entity(actor).is_some() {
            Self::sound(host, actor, "tech1");
        }
        resistance_damage(take, held)
    }

    /// `haste`: time-accel ownership.
    pub fn haste(host: &impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId) -> bool {
        Self::has(host, states, actor, 3)
    }

    /// `strengthSound`: throttled tech2 hum (tech2x under quad).
    pub fn strength_sound(host: &mut impl Q2MpHost, states: &mut HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId) -> bool {
        if !Self::has(host, states, actor, 2) {
            return false;
        }
        let now = host.now();
        let timer = states.get(actor).map(|s| s.tech_sound_time).unwrap_or(0.0);
        if tech_sound_cadence(timer, now).is_none() {
            return true;
        }
        if let Some(state) = states.get_mut(actor) {
            state.tech_sound_time = now + TECH_SOUND_THROTTLE;
        }
        let name = if host.quad_until(actor) > now { "tech2x" } else { "tech2" };
        Self::sound(host, actor, name);
        true
    }

    /// `hasteSound`: throttled tech3 hum.
    pub fn haste_sound(host: &mut impl Q2MpHost, states: &mut HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId) {
        if !Self::haste(host, states, actor) {
            return;
        }
        let now = host.now();
        let timer = states.get(actor).map(|s| s.tech_sound_time).unwrap_or(0.0);
        if tech_sound_cadence(timer, now).is_none() {
            return;
        }
        if let Some(state) = states.get_mut(actor) {
            state.tech_sound_time = now + TECH_SOUND_THROTTLE;
        }
        Self::sound(host, actor, "tech3");
    }

    /// `hasRegeneration` ownership.
    pub fn has_regeneration(host: &impl Q2MpHost, states: &HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId) -> bool {
        Self::has(host, states, actor, 4)
    }

    /// `regenerate`: +5 health/armor to 150 with the tech4 hum.
    pub fn regenerate(host: &mut impl Q2MpHost, states: &mut HashMap<ActorId, Q2CtfPlayerState>, actor: &ActorId) {
        if !Self::has_regeneration(host, states, actor) {
            return;
        }
        let now = host.now();
        let (regen_time, sound_time) = match states.get(actor) {
            Some(state) => (state.regen_time, state.tech_sound_time),
            None => return,
        };
        let health = host.health(actor);
        let (armor_kind, armor_points) = host.armor(actor);
        let armor = if armor_kind == "none" { 0 } else { armor_points };
        let Some(outcome) = tech_regen(true, regen_time, now, health, armor, sound_time) else { return; };
        if outcome.health != health {
            host.set_health(actor, outcome.health);
        }
        if outcome.armor != armor {
            host.set_armor_points(actor, outcome.armor);
        }
        if let Some(state) = states.get_mut(actor) {
            state.regen_time = outcome.regen_time;
            state.tech_sound_time = outcome.tech_sound_time;
        }
        if outcome.plays_sound {
            Self::sound(host, actor, "tech4");
        }
    }
}

#[cfg(test)]
mod q2_ctf_techs_tests {
    use super::*;

    #[test]
    fn techs() {
        assert_eq!(TECHS.len(), 4);
        assert_eq!(tech_name("item_tech2"), Some("Power Amplifier"));
        assert_eq!(tech_name("unknown"), None);
        assert_eq!(spot_walk(0.99), 15);
        assert_eq!(spot_walk(0.5), 8);
        assert_eq!(strength_damage(10, true), 20);
        assert_eq!(strength_damage(10, false), 10);
        assert_eq!(strength_damage(0, true), 0);
        assert_eq!(resistance_damage(10, true), 5);
        assert_eq!(resistance_damage(11, true), 5);
        assert_eq!(resistance_damage(10, false), 10);
        assert_eq!(sound_volume(3), 0.2);
        assert_eq!(sound_volume(0), 1.0);
        assert_eq!(regen_health(200), 150);
        assert_eq!(regen_armor(100), 105);
        assert_eq!(regen_delay(true, true), 1.0);
        assert_eq!(regen_delay(true, false), 0.5);
        assert_eq!(regen_delay(false, false), 0.0);
        assert_eq!(TECH_TIMEOUT, 60.0);
        assert_eq!(TECH_SETUP_VETO, 524288);
    }

    #[test]
    fn scoreboard() {
        assert_eq!(LOCATION_PRIORITIES.len(), 25);
        assert_eq!(location_priority("item_flag_team1"), Some(1));
        assert_eq!(location_priority("weapon_bfg"), Some(3));
        assert_eq!(location_priority("weapon_shotgun"), Some(4));
        assert_eq!(location_priority("item_pack"), Some(8));
        assert_eq!(location_priority("unknown"), None);
        assert_eq!(row_cmp((10, 5), (10, 2)), std::cmp::Ordering::Greater);
        assert_eq!(row_cmp((20, 9), (10, 1)), std::cmp::Ordering::Less);
        assert_eq!(capped_ping(5000), 999);
        assert!(layout_fits(500, 400));
        assert!(!layout_fits(500, 500));
        assert_eq!(total_text(7, 3), "   7/3  ");
        assert_eq!(SCOREBOARD_ROWS, 16);
        assert_eq!(ROW_Y_BASE, 42);
    }

    #[test]
    fn live_techs() {
        assert_eq!(
            tech_pickup(true, false, 0.0, 10.0),
            TechPickup::BlockedPhase
        );
        assert_eq!(tech_pickup(false, true, 0.0, 10.0), TechPickup::AlreadyHeld);
        assert_eq!(tech_pickup(false, true, 9.0, 10.0), TechPickup::Throttled);
        assert_eq!(tech_pickup(false, false, 0.0, 10.0), TechPickup::Accepted);
        // Spawn walk: 0 steps → 0; 1 step → 0; 5 spots, 6 steps wraps to -1 → 0.
        assert_eq!(tech_spawn_spot(0.0, 5), Some(0));
        assert_eq!(tech_spawn_spot(1.0 / 16.0 + 0.001, 5), Some(0));
        assert_eq!(tech_spawn_spot(0.99, 5), Some(2));
        assert_eq!(tech_spawn_spot(0.5, 0), None);
        // Regen: full HP/armor → no sound; damaged → +5/+5 with 1.0 delay.
        assert!(tech_regen(false, 0.0, 10.0, 100, 100, 0.0).is_none());
        assert!(tech_regen(true, 20.0, 10.0, 100, 100, 0.0).is_none());
        let out = tech_regen(true, 0.0, 10.0, 100, 0, 0.0).unwrap();
        assert_eq!(out.health, 105);
        assert_eq!(out.regen_time, 10.5);
        assert!(out.plays_sound);
        let out = tech_regen(true, 0.0, 10.0, 100, 100, 20.0).unwrap();
        assert!(!out.plays_sound);
        assert_eq!(out.tech_sound_time, 20.0);
        assert_eq!(tech_sound_cadence(0.0, 10.0), Some(11.0));
        assert_eq!(tech_sound_cadence(15.0, 10.0), None);
        let scatter = tech_scatter(0.5, 0.0, 42.0);
        assert_eq!(scatter, [0.0, -300.0, 42.0]);
        assert!(tech_setup_veto(TECH_SETUP_VETO));
        assert!(!tech_setup_veto(0));
        assert_eq!(strength_damage(10, true), 20);
        assert_eq!(resistance_damage(11, true), 5);
    }
}
