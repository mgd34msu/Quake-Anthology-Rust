// SPDX-License-Identifier: GPL-2.0-or-later
//! Combat helpers. Port of `bots/behavior/q3/ai-combat.ts` (pure
//! visibility/combat constants; `botFindEnemy`/`botAimAtEnemy`
//! remain staged).

pub const MAX_VISIBLE_ENEMIES: usize = 24;

pub const EF_FIRING: i32 = 0x100;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const EF_TALK: i32 = 0x1000;
pub const PW_QUAD: i32 = 1 << 1;
pub const PW_INVIS: i32 = 1 << 4;
pub const PW_REDFLAG: i32 = 1 << 7;
pub const PW_BLUEFLAG: i32 = 1 << 8;
pub const PW_NEUTRALFLAG: i32 = 1 << 9;
pub const PM_SPECTATOR: i32 = 2;
pub const PM_DEAD: i32 = 3;

use super::observations::AasEntityInfo;

pub fn entity_is_shooting(info: &AasEntityInfo) -> bool {
    (info.flags & EF_FIRING) != 0
}
pub fn entity_is_chatting(info: &AasEntityInfo) -> bool {
    (info.flags & EF_TALK) != 0
}
pub fn entity_has_quad(info: &AasEntityInfo) -> bool {
    (info.powerups & PW_QUAD) != 0
}
pub fn entity_has_kamikaze(info: &AasEntityInfo) -> bool {
    (info.flags & EF_KAMIKAZE) != 0
}
pub fn entity_carries_flag(info: &AasEntityInfo, missionpack: bool) -> bool {
    let mut mask = PW_REDFLAG | PW_BLUEFLAG;
    if missionpack {
        mask |= PW_NEUTRALFLAG;
    }
    (info.powerups & mask) != 0
}

/// `entityIsInvisible` port.
pub fn entity_is_invisible(info: &AasEntityInfo, missionpack: bool) -> bool {
    !entity_carries_flag(info, missionpack) && (info.powerups & PW_INVIS) != 0
}

/// `entityCarriesCubes` port.
pub fn entity_carries_cubes(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    info: &AasEntityInfo,
) -> bool {
    use crate::behavior::q3::ai_orders::GT_HARVESTER;
    context.deathmatch.gametype == GT_HARVESTER && info.generic1 > 0
}

/// `botCheckForGrenades` port.
pub fn bot_check_for_grenades(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    entity: &BotEventEntity,
) {
    use crate::behavior::q3::arsenal_knowledge::WP_GRENADE_LAUNCHER;
    if entity.e_type == ET_MISSILE && entity.weapon == WP_GRENADE_LAUNCHER {
        context.library.move_states.add_avoid_spot(
            state.ms,
            entity.pos_base,
            160.0,
            crate::behavior::q3::movement_state::BotAvoidSpotType::Always as i32,
        );
    }
}

/// `botCheckForProxMines` port (team probe staged via EventHost).
pub fn bot_check_for_prox_mines<H: EventHost>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    entity: &BotEventEntity,
    host: &H,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::arsenal_knowledge::WP_PROX_LAUNCHER;
    if entity.e_type != ET_MISSILE
        || entity.weapon != WP_PROX_LAUNCHER
        || entity.generic1 == host.bot_team(state)
    {
        return;
    }
    if !(bot_inventory_value(state, BotInventory::PLASMAGUN as usize) > 0
        && bot_inventory_value(state, BotInventory::CELLS as usize) > 0)
        && !(bot_inventory_value(state, BotInventory::ROCKETLAUNCHER as usize) > 0
            && bot_inventory_value(state, BotInventory::ROCKETS as usize) > 0)
        && !(bot_inventory_value(state, BotInventory::BFG10K as usize) > 0
            && bot_inventory_value(state, BotInventory::BFGAMMO as usize) > 0)
    {
        return;
    }
    context.library.move_states.add_avoid_spot(
        state.ms,
        entity.pos_base,
        160.0,
        crate::behavior::q3::movement_state::BotAvoidSpotType::Always as i32,
    );
    if state.num_prox_mines >= crate::behavior::q3::ai_definitions::MAX_PROXMINES as i32 {
        return;
    }
    state.prox_mines[state.num_prox_mines as usize] = entity.number;
    state.num_prox_mines += 1;
}

/// `botCheckForKamikazeBody` port.
pub fn bot_check_for_kamikaze_body(
    state: &mut crate::behavior::q3::ai_state::BotState,
    entity: &BotEventEntity,
) {
    if (entity.e_flags & EF_KAMIKAZE) != 0 && (entity.e_flags & 1) != 0 {
        state.kamikaze_body = entity.number;
    }
}

/// `botCheckEvents` port.
pub fn bot_check_events<H: EventHost>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    entity: &BotEventEntity,
    host: &H,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::ai_orders::GT_1FCTF;
    if entity.number < 0 || entity.number >= state.entity_event_time.len() as i32 {
        return;
    }
    let last_time = state.entity_event_time[entity.number as usize];
    let current_time = host.entity_event_time(entity.number);
    if last_time == current_time {
        return;
    }
    state.entity_event_time[entity.number as usize] = current_time;
    let event = if entity.e_type > ET_EVENTS {
        entity.e_type - ET_EVENTS
    } else {
        entity.event
    } & !EV_EVENT_BITS;
    match event {
        EV_OBITUARY => {
            let target = entity.other_entity_num;
            let attacker = entity.other_entity_num2;
            let mode = entity.event_parm;
            if target == state.client {
                state.bot_death_type = mode;
                state.last_killed_by = attacker;
                state.bot_suicide =
                    target == attacker || target == ENTITYNUM_NONE || target == ENTITYNUM_WORLD;
                state.num_deaths = state.num_deaths.wrapping_add(1);
            } else if attacker == state.client {
                state.enemy_death_type = mode;
                state.last_killed_player = target;
                state.killed_enemy_time = context.time;
                state.num_kills = state.num_kills.wrapping_add(1);
            } else if attacker == state.enemy && target == attacker {
                state.enemy_suicide = true;
            }
            if state.product == "missionpack"
                && context.deathmatch.gametype == GT_1FCTF
                && (host.entity_powerups(target) & PW_NEUTRALFLAG) != 0
                && !host.entity_same_team(target)
            {
                state.neutral_flag_status = 3;
                state.flag_status_changed = true;
            }
        }
        EV_GLOBAL_SOUND => {
            if entity.event_parm < 0 || entity.event_parm > 256 {
                host.engine_print(&format!(
                    "EV_GLOBAL_SOUND: eventParm ({}) out of range\n",
                    entity.event_parm
                ));
                return;
            }
            let sound = context
                .configstrings
                .get(&(288usize + entity.event_parm as usize))
                .cloned()
                .unwrap_or_default();
            let sound = sound.chars().take(127).collect::<String>();
            if state.product == "missionpack" && sound == "sound/items/kamikazerespawn.wav" {
                bot_dont_avoid(context, state, "Kamikaze");
            } else if sound == "sound/items/poweruprespawn.wav" {
                bot_go_for_powerups(context, state);
            }
        }
        EV_GLOBAL_TEAM_SOUND => {
            use crate::behavior::q3::ai_orders::GT_CTF;
            if context.deathmatch.gametype == GT_CTF {
                if entity.event_parm == GTS_RED_CAPTURE || entity.event_parm == GTS_BLUE_CAPTURE {
                    state.blue_flag_status = 0;
                    state.red_flag_status = 0;
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_RED_RETURN {
                    state.blue_flag_status = 0;
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_BLUE_RETURN {
                    state.red_flag_status = 0;
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_RED_TAKEN {
                    state.blue_flag_status = 1;
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_BLUE_TAKEN {
                    state.red_flag_status = 1;
                    state.flag_status_changed = true;
                }
            } else if state.product == "missionpack" && context.deathmatch.gametype == GT_1FCTF {
                if entity.event_parm == GTS_RED_CAPTURE
                    || entity.event_parm == GTS_BLUE_CAPTURE
                    || entity.event_parm == GTS_RED_RETURN
                    || entity.event_parm == GTS_BLUE_RETURN
                {
                    state.neutral_flag_status = 0;
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_RED_TAKEN {
                    state.neutral_flag_status =
                        if host.bot_team(state) == crate::behavior::q3::ai_orders::TEAM_RED {
                            2
                        } else {
                            1
                        };
                    state.flag_status_changed = true;
                } else if entity.event_parm == GTS_BLUE_TAKEN {
                    state.neutral_flag_status =
                        if host.bot_team(state) == crate::behavior::q3::ai_orders::TEAM_BLUE {
                            2
                        } else {
                            1
                        };
                    state.flag_status_changed = true;
                }
            }
        }
        EV_PLAYER_TELEPORT_IN => {
            context.deathmatch.last_teleport_origin = entity.origin;
            context.deathmatch.last_teleport_time = context.time;
        }
        EV_GENERAL_SOUND => {
            if entity.number == state.client {
                if entity.event_parm < 0 || entity.event_parm > 256 {
                    host.engine_print(&format!(
                        "EV_GENERAL_SOUND: eventParm ({}) out of range\n",
                        entity.event_parm
                    ));
                    return;
                }
                let sound = context
                    .configstrings
                    .get(&(288usize + entity.event_parm as usize))
                    .cloned()
                    .unwrap_or_default();
                let sound = sound.chars().take(127).collect::<String>();
                if sound == "*falling1.wav"
                    && bot_inventory_value(state, BotInventory::TELEPORTER as usize) > 0
                {
                    context.library.actions.use_flag(state.client as usize);
                }
            }
        }
        _ => {}
    }
}

/// `botCheckSnapshot` port.
pub fn bot_check_snapshot<E: EventHost, S: SnapshotHost>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    event_host: &E,
    snapshot_host: &S,
) {
    context.library.move_states.add_avoid_spot(
        state.ms,
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        0.0,
        crate::behavior::q3::movement_state::BotAvoidSpotType::Clear as i32,
    );
    state.kamikaze_body = 0;
    state.num_prox_mines = 0;
    for entity in snapshot_host.snapshot_entities(state.client) {
        bot_check_events(context, state, &entity, event_host);
        bot_check_for_grenades(context, state, &entity);
        if state.product == "missionpack" {
            bot_check_for_prox_mines(context, state, &entity, event_host);
            bot_check_for_kamikaze_body(state, &entity);
        }
    }
    if let Some(mut player) = snapshot_host.self_entity(state.client) {
        let (event, parm) = snapshot_host.external_event(state.client);
        player.event = event;
        player.event_parm = parm;
        bot_check_events(context, state, &player, event_host);
    }
}

pub const CONTENT_SOLID: i32 = 1;
pub const CONTENT_LAVA: i32 = 8;
pub const CONTENT_SLIME: i32 = 16;
pub const CONTENT_WATER: i32 = 32;
pub const CONTENT_FOG: i32 = 64;
pub const CONTENT_PLAYERCLIP: i32 = 0x10000;
pub const CONTENT_LIQUID: i32 = CONTENT_LAVA | CONTENT_SLIME | CONTENT_WATER;
pub const EF_TELEPORT_BIT: i32 = 4;
pub const WEAPON_STATE_RAISING: i32 = 1;
/// (weapon inventory, ammo inventory, strict minimum) triples,
/// `TS botHasPersistantPowerupAndWeapon`.
pub const PERSISTANT_WEAPONS: [(i32, i32, i32); 8] = [
    (
        crate::behavior::q3::ai_definitions::BotInventory::BFG10K as i32,
        crate::behavior::q3::ai_definitions::BotInventory::BFGAMMO as i32,
        7,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::RAILGUN as i32,
        crate::behavior::q3::ai_definitions::BotInventory::SLUGS as i32,
        5,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::LIGHTNING as i32,
        crate::behavior::q3::ai_definitions::BotInventory::LIGHTNINGAMMO as i32,
        50,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::ROCKETLAUNCHER as i32,
        crate::behavior::q3::ai_definitions::BotInventory::ROCKETS as i32,
        5,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::NAILGUN as i32,
        crate::behavior::q3::ai_definitions::BotInventory::NAILS as i32,
        5,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::PROXLAUNCHER as i32,
        crate::behavior::q3::ai_definitions::BotInventory::MINES as i32,
        5,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::CHAINGUN as i32,
        crate::behavior::q3::ai_definitions::BotInventory::BELT as i32,
        40,
    ),
    (
        crate::behavior::q3::ai_definitions::BotInventory::PLASMAGUN as i32,
        crate::behavior::q3::ai_definitions::BotInventory::CELLS as i32,
        20,
    ),
];

use quake_contracts::math::Vec3;
use quake_core::math::vector_to_angles;
use quake_core::math::{add3, dot3, length3, scale3, sub3};

fn f32v(v: f64) -> f64 {
    v as f32 as f64
}
fn f32i(v: f32) -> f64 {
    v as f64
}

fn qvm_float_to_int(value: f64) -> i32 {
    let stored = value as f32;
    if (-2147483648.0..2147483648.0).contains(&stored) {
        stored.trunc() as i32
    } else {
        -2147483648
    }
}

pub fn bot_inventory_value(state: &crate::behavior::q3::ai_state::BotState, index: usize) -> i32 {
    state.inventory_value(index)
}

pub fn bot_update_battle_inventory(
    state: &mut crate::behavior::q3::ai_state::BotState,
    enemy_origin: Vec3,
) {
    let direction = sub3(enemy_origin, state.origin);
    let height = f32v(direction.z as f64);
    let horizontal = f32v(length3(quake_contracts::math::Vec3 {
        x: direction.x,
        y: direction.y,
        z: 0.0,
    }) as f64);
    state.set_inventory(
        super::ai_definitions::BotInventory::ENEMY_HEIGHT as usize,
        qvm_float_to_int(height),
    );
    state.set_inventory(
        super::ai_definitions::BotInventory::ENEMY_HORIZONTAL_DIST as usize,
        qvm_float_to_int(horizontal),
    );
}

pub fn entity_is_dead_through_pm(info: &AasEntityInfo, pm_type: i32) -> bool {
    if info.number < 0 || info.number >= 64 {
        return false;
    }
    pm_type != 0
}

fn in_field_of_vision_mut(viewangles: Vec3, fov: f64, angles: &mut Vec3) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    fn qmod(v: f64) -> f64 {
        (v % 360.0 + 360.0) % 360.0
    }
    for axis in [0, 1] {
        let angle = f(qmod(if axis == 0 {
            viewangles.x as f64
        } else {
            viewangles.y as f64
        }));
        let target = f(qmod(if axis == 0 {
            angles.x as f64
        } else {
            angles.y as f64
        }));
        if axis == 0 {
            angles.x = target as f32;
        } else {
            angles.y = target as f32;
        }
        let mut diff = f(target - angle);
        if target > angle {
            if diff > 180.0 {
                diff = f(diff - 360.0);
            }
        } else if diff < -180.0 {
            diff = f(diff + 360.0);
        }
        let half = f(fov * 0.5);
        if diff > half || diff < -half {
            return false;
        }
    }
    true
}

pub fn in_field_of_vision(
    view_angles: &quake_contracts::math::Vec3,
    fov: f64,
    angles: &quake_contracts::math::Vec3,
) -> bool {
    let mut copy = *angles;
    in_field_of_vision_mut(*view_angles, fov, &mut copy)
}

/// `botEntityVisible` fog falloff (`1 / max(1, d*0.001)`).
pub fn visible_score(distance_squared: f64) -> f64 {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if distance_squared < 0.0 {
        return 0.0;
    }
    // TS: f(f(1 / Math.max(1, f(fogDistanceSquared * f(0.001)))) * waterFactor)
    // with waterFactor = 1 on the live path.
    f(1.0 / (1.0 + f(distance_squared * f(0.001))))
}

pub fn bot_is_dead(pm_type: i32) -> bool {
    pm_type == PM_DEAD
}

pub fn bot_is_observer_pm(pm_type: i32) -> bool {
    pm_type == PM_SPECTATOR
}

pub fn bot_feeling_bad(melee: bool, health: i32, weakness: i32) -> i32 {
    if melee || health < 40 {
        return 100;
    }
    if weakness > 0 {
        return weakness;
    }
    if health < 60 {
        return 80;
    }
    0
}

/// Game-side surface for the combat drives.
pub trait CombatHost {
    fn entity_info(&self, entity: i32) -> AasEntityInfo;
    fn entity_is_dead(&self, info: &AasEntityInfo) -> bool;
    fn same_team(&self, client: i32) -> bool;
    fn characteristic(&self, state: &crate::behavior::q3::ai_state::BotState, index: i32) -> f64;
    fn time(&self) -> f64;
    fn missionpack(&self) -> bool;
    fn gametype(&self) -> i32;
    fn maxclients(&self) -> i32;
    fn last_teleport_time(&self) -> f64;
    fn last_teleport_origin(&self) -> Vec3;
    fn obelisk_goal(&self, red_team: bool) -> i32;
    fn obelisk_origin(&self, red_team: bool) -> Vec3;
    fn point_contents(&self, point: Vec3) -> i32;
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        pass_entity: i32,
        mask: i32,
    ) -> crate::behavior::q3::game_host::ServerTraceResult;
    fn team(&self, state: &crate::behavior::q3::ai_state::BotState) -> i32;
    fn carrying_objective(&self, state: &crate::behavior::q3::ai_state::BotState) -> bool;
    fn aggression(&self, state: &crate::behavior::q3::ai_state::BotState) -> f64;
    fn feeling_bad(&self, state: &crate::behavior::q3::ai_state::BotState) -> i32;
    fn battle_retreat(
        &self,
        state: &mut crate::behavior::q3::ai_state::BotState,
        enemy_origin: Vec3,
    ) -> bool;
    fn random(&self) -> f64 {
        0.0
    }
    /// `context.game.random.crandom()`; staged default for stubs.
    fn crandom(&self) -> f64 {
        0.0
    }
    fn entity_activator_frame(&self, _entity: i32) -> i32 {
        0
    }
    fn entity_same_team(&self, _entity: i32) -> bool {
        false
    }
    fn viewheight(&self, _state: &crate::behavior::q3::ai_state::BotState) -> f64 {
        0.0
    }
    fn box_trace(
        &self,
        start: Vec3,
        end: Vec3,
        pass_entity: i32,
        mask: i32,
        _mins: Vec3,
        _maxs: Vec3,
    ) -> crate::behavior::q3::game_host::ServerTraceResult {
        self.trace(start, end, pass_entity, mask)
    }
    /// `navigation.predictClientMovement` (staged: no movement provider).
    fn predict_client_movement(
        &self,
        _query: crate::behavior::q3::navigation::BotMovementPrediction,
    ) -> Option<Vec3> {
        None
    }
    /// `navigation.predictVisiblePosition` (staged: no navigation graph).
    fn predict_visible_position(
        &self,
        _origin: Vec3,
        _area: i32,
        _goal: crate::behavior::library::goals::BotGoal,
        _travel_flags: i32,
    ) -> Option<Vec3> {
        None
    }
}

/// `botEntityVisible` port.
pub fn bot_entity_visible<H: CombatHost>(
    host: &H,
    viewer: i32,
    eye: Vec3,
    viewangles: Vec3,
    fov: f64,
    entity: i32,
) -> f64 {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let info = host.entity_info(entity);
    let mut middle = add3(info.origin, scale3(add3(info.mins, info.maxs), 0.5));
    let mut angles = vector_to_angles(sub3(middle, eye));
    if !in_field_of_vision_mut(viewangles, fov, &mut angles) {
        return 0.0;
    }
    let contents = host.point_contents(eye);
    let in_fog = (contents & CONTENT_FOG) != 0;
    let in_water = (contents & CONTENT_LIQUID) != 0;
    let mut best_visibility = 0.0f64;
    for i in 0..3 {
        let mut mask = CONTENT_SOLID | CONTENT_PLAYERCLIP;
        let (mut pass, mut hit, mut start, mut end) = (viewer, entity, eye, middle);
        if (host.point_contents(middle) & CONTENT_LIQUID) != 0 {
            mask |= CONTENT_LIQUID;
        }
        if in_water {
            if (mask & CONTENT_LIQUID) == 0 {
                pass = entity;
                hit = viewer;
                start = middle;
                end = eye;
            }
            mask ^= CONTENT_LIQUID;
        }
        let mut trace = host.trace(start, end, pass, mask);
        // Note: TS botAITrace zeroes contents, so this arm is dead
        // in the source; out-of-water probe is the only live path.
        let water_factor = 1.0f64;
        if trace.fraction >= 1.0 || trace.entity_num == hit {
            let other_in_fog = (host.point_contents(middle) & CONTENT_FOG) != 0;
            let mut fog_distance_squared = 0.0f64;
            if in_fog && other_in_fog {
                let direction = sub3(trace.end, eye);
                fog_distance_squared = dot3(direction, direction) as f64;
            } else if in_fog {
                trace = host.trace(trace.end, eye, viewer, CONTENT_FOG);
                let direction = sub3(eye, trace.end);
                fog_distance_squared = dot3(direction, direction) as f64;
            } else if other_in_fog {
                end = trace.end;
                trace = host.trace(eye, end, viewer, CONTENT_FOG);
                let direction = sub3(end, trace.end);
                fog_distance_squared = dot3(direction, direction) as f64;
            }
            let visibility = f(visible_score(fog_distance_squared) * water_factor);
            if visibility > best_visibility {
                best_visibility = visibility;
            }
            if best_visibility >= f(0.95) {
                return best_visibility;
            }
        }
        if i == 0 {
            middle = add3(
                middle,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: info.mins.z,
                },
            );
        } else if i == 1 {
            middle = add3(
                middle,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: f((info.maxs.z - info.mins.z) as f64) as f32,
                },
            );
        }
    }
    best_visibility
}

/// `botWantsToRetreat` port.
pub fn bot_wants_to_retreat<H: CombatHost>(
    host: &H,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    if host.carrying_objective(state) {
        return true;
    }
    if host.missionpack() && host.gametype() == super::ai_orders::GT_OBELISK {
        if state.ltg_type
            == crate::behavior::q3::ai_definitions::BotLongTermGoal::ATTACKENEMYBASE as i32
            && (state.enemy != host.obelisk_goal(true) || state.enemy != host.obelisk_goal(false))
        {
            return true;
        }
        return host.feeling_bad(state) > 50;
    }
    if state.enemy >= 0 && entity_carries_flag(&host.entity_info(state.enemy), host.missionpack()) {
        return false;
    }
    state.ltg_type == crate::behavior::q3::ai_definitions::BotLongTermGoal::GETFLAG as i32
        || host.aggression(state) < 50.0
}

/// `botFindEnemy` port.
pub fn bot_find_enemy<H: CombatHost>(
    host: &H,
    state: &mut crate::behavior::q3::ai_state::BotState,
    current_enemy: i32,
) -> bool {
    use crate::behavior::library::character::Characteristic;
    let alertness = host.characteristic(state, Characteristic::Alertness as i32);
    let easy_fragger = host.characteristic(state, Characteristic::EasyFragger as i32);
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let health = bot_inventory_value(
        state,
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
    );
    let health_decreased = state.last_health > health;
    state.last_health = health;
    let mut current_distance = 0.0f64;
    if current_enemy >= 0 {
        let info = host.entity_info(current_enemy);
        if entity_carries_flag(&info, host.missionpack()) {
            return false;
        }
        let direction = sub3(info.origin, state.origin);
        current_distance = dot3(direction, direction) as f64;
    }
    if host.missionpack() && host.gametype() == super::ai_orders::GT_OBELISK {
        let goal_entity = if host.team(state) == super::ai_orders::TEAM_RED {
            host.obelisk_goal(false)
        } else {
            host.obelisk_goal(true)
        };
        let trace = host.trace(
            state.eye,
            add3(
                host.obelisk_origin(host.team(state) == super::ai_orders::TEAM_RED),
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ),
            state.client,
            CONTENT_SOLID,
        );
        if trace.fraction >= 1.0 || trace.entity_num == goal_entity {
            if goal_entity == state.enemy {
                return false;
            }
            state.enemy = goal_entity;
            state.enemy_sight_time = host.time();
            state.enemy_suicide = false;
            state.enemy_death_time = 0.0;
            state.enemy_visible_time = host.time();
            return true;
        }
    }
    let maxclients = host.maxclients();
    for client in 0..maxclients.min(64) {
        if client == state.client || client == current_enemy {
            continue;
        }
        let info = host.entity_info(client);
        if !info.valid || host.entity_is_dead(&info) || info.number == state.entity_num {
            continue;
        }
        if entity_is_invisible(&info, host.missionpack()) && !entity_is_shooting(&info) {
            continue;
        }
        if easy_fragger < 0.5 && entity_is_chatting(&info) {
            continue;
        }
        if host.last_teleport_time() > f(host.time() - 3.0) {
            let direction = sub3(info.origin, host.last_teleport_origin());
            if (dot3(direction, direction) as f64) < 70.0 * 70.0 {
                continue;
            }
        }
        let direction = sub3(info.origin, state.origin);
        let distance = dot3(direction, direction) as f64;
        if !entity_carries_flag(&info, host.missionpack())
            && current_enemy >= 0
            && distance > current_distance
        {
            continue;
        }
        let alert_range = f(900.0 + f(alertness * 4000.0));
        if distance > f(alert_range * alert_range) || host.same_team(client) {
            continue;
        }
        let fov =
            if current_enemy < 0 && (health_decreased || entity_is_shooting(&info)) {
                360.0
            } else {
                f(180.0
                    - f(90.0 - f(f32::min(810.0 * 810.0, distance as f32) as f64 / (810.0 * 9.0))))
            };
        if bot_entity_visible(
            host,
            state.entity_num,
            state.eye,
            state.viewangles,
            fov,
            client,
        ) <= 0.0
        {
            continue;
        }
        if current_enemy < 0
            && distance > 100.0 * 100.0
            && !health_decreased
            && !entity_is_shooting(&info)
            && !in_field_of_vision(
                &info.angles,
                90.0,
                &vector_to_angles(sub3(state.origin, info.origin)),
            )
        {
            bot_update_battle_inventory(state, info.origin);
            if bot_wants_to_retreat(host, state) {
                continue;
            }
        }
        state.enemy = info.number;
        state.enemy_sight_time = if current_enemy >= 0 {
            f(host.time() - 2.0)
        } else {
            host.time()
        };
        state.enemy_suicide = false;
        state.enemy_death_time = 0.0;
        state.enemy_visible_time = host.time();
        return true;
    }
    false
}

/// `botInLavaOrSlime` port.
pub fn bot_in_lava_or_slime<M: super::ai_navigation::MovementHost>(
    host: &M,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    (host.point_contents(add3(
        state.origin,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: -23.0,
        },
    )) & (CONTENT_LAVA | CONTENT_SLIME))
        != 0
}

/// `botCheckAir` port.
pub fn bot_check_air<M: super::ai_navigation::MovementHost>(
    host: &M,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    if bot_inventory_value(state, BotInventory::ENVIRONMENTSUIT as usize) <= 0
        && (host.point_contents(state.eye) & CONTENT_LIQUID) != 0
    {
        return;
    }
    state.last_air_time = context.time;
}

/// `botCanAndWantsToRocketJump` port (decomposed: callers
/// preload cvar + inventory slots; the WEAPONJUMPING
/// characteristic arm stays staged).
pub fn bot_can_and_wants_to_rocket_jump(
    enabled: bool,
    launcher: i32,
    rockets: i32,
    quad: i32,
    health: i32,
    armor: i32,
) -> bool {
    if !enabled {
        return false;
    }
    if launcher <= 0 || rockets < 3 {
        return false;
    }
    if quad != 0 || health < 60 {
        return false;
    }
    if health < 90 && armor < 40 {
        return false;
    }
    true
}

/// `botHasPersistantPowerupAndWeapon` port (decomposed: callers
/// preload inventory slots).
pub fn bot_has_persistant_powerup_and_weapon(
    missionpack: bool,
    persistent: bool,
    health: i32,
    armor: i32,
    weapons: &[(i32, i32, i32)],
) -> bool {
    if missionpack && !persistent {
        return false;
    }
    if health < 60 {
        return false;
    }
    if health < 80 && armor < 40 {
        return false;
    }
    weapons.iter().any(|&(w, a, want)| w > 0 && a > want)
}

/// State wrapper for `botHasPersistantPowerupAndWeapon`.
pub fn bot_has_persistant_powerup_and_weapon_state(
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotInventory;
    let health = bot_inventory_value(state, BotInventory::HEALTH as usize);
    let armor = bot_inventory_value(state, BotInventory::ARMOR as usize);
    if state.product == "missionpack"
        && [
            BotInventory::SCOUT as usize,
            BotInventory::GUARD as usize,
            BotInventory::DOUBLER as usize,
            BotInventory::AMMOREGEN as usize,
        ]
        .iter()
        .all(|&i| bot_inventory_value(state, i) == 0)
    {
        return false;
    }
    if health < 60 {
        return false;
    }
    if health < 80 && armor < 40 {
        return false;
    }
    PERSISTANT_WEAPONS.iter().any(|&(w, a, want)| {
        bot_inventory_value(state, w as usize) > 0 && bot_inventory_value(state, a as usize) > want
    })
}

/// `botDontAvoid` port.
pub fn bot_dont_avoid(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    item_name: &str,
) {
    use crate::behavior::library::goals::GoalNameQuery;
    let mut index = -1i32;
    loop {
        let Some(goal) =
            context
                .library
                .goals
                .get_level_item_goal(index, &GoalNameQuery::Text(item_name), None)
        else {
            break;
        };
        index = goal.number;
        context
            .library
            .goals
            .remove_from_avoid_goals(state.gs, goal.number);
    }
}

/// `botGoForPowerups` port.
pub fn bot_go_for_powerups(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    for name in [
        "Quad Damage",
        "Regeneration",
        "Battle Suit",
        "Speed",
        "Invisibility",
    ] {
        bot_dont_avoid(context, state, name);
    }
    state.ltg_time = 0.0;
}

/// `botWantsToHelp` port (TS stub returning true).
pub fn bot_wants_to_help() -> bool {
    true
}

/// `botChooseWeapon` port.
pub fn bot_choose_weapon(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    knowledge: &mut crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) {
    if state.weapon_state != WEAPON_STATE_RAISING && state.weapon_state != 2 {
        let weapon = knowledge.choose_weapon(&mut context.library, state);
        if state.weapon_num != weapon {
            state.weapon_change_time = context.time;
        }
        state.weapon_num = weapon;
    }
    context
        .library
        .actions
        .select_weapon(state.client as usize, state.weapon_num);
}

fn carrying_objective(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotInventory;
    let gt = context.deathmatch.gametype;
    crate::behavior::q3::ai_orders::bot_ctf_carrying_flag(
        gt,
        bot_inventory_value(state, BotInventory::REDFLAG as usize),
        bot_inventory_value(state, BotInventory::BLUEFLAG as usize),
    ) != 0
        || (state.product == "missionpack"
            && (crate::behavior::q3::ai_orders::bot_1fctf_carrying_flag(
                gt,
                bot_inventory_value(state, BotInventory::NEUTRALFLAG as usize),
            ) || crate::behavior::q3::ai_orders::bot_harvester_carrying_cubes(
                gt,
                bot_inventory_value(state, BotInventory::REDCUBE as usize),
                bot_inventory_value(state, BotInventory::BLUECUBE as usize),
            )))
}

fn bot_team_leader_for(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    let leader_name = state.team_leader.clone();
    let client = crate::behavior::q3::ai_orders::client_from_name(context, &leader_name);
    if client < 0 {
        return false;
    }
    match context.states.get(client as usize) {
        Some(leader) => leader.inuse,
        None => false,
    }
}

fn carrier_within(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    entity: i32,
    distance: f64,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if entity < 0 {
        return false;
    }
    let direction = sub3(bot_entity_info(context, entity).origin, state.origin);
    (dot3(direction, direction) as f64) < f(distance * distance)
}

fn goal_visible_within<M: super::ai_navigation::MovementHost + CombatHost>(
    host: &M,
    state: &crate::behavior::q3::ai_state::BotState,
    goal: &crate::behavior::q3::ai_state::BotGoalState,
    distance: f64,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let target = add3(
        goal.origin,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    let direction = sub3(state.origin, target);
    if (dot3(direction, direction) as f64) >= f(distance * distance) {
        return false;
    }
    let trace = <M as CombatHost>::trace(host, state.eye, target, state.client, CONTENT_SOLID);
    trace.fraction >= 1.0 || trace.entity_num == goal.entity
}

pub fn bot_entity_info(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    entity: i32,
) -> AasEntityInfo {
    context.observations.info(entity)
}

/// `botSetTeleportTime` port (`curPs.eFlags` via host probe).
pub fn bot_set_teleport_time<H: PlayerStateHost>(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    host: &H,
) {
    let e_flags = host.player_eflags();
    if ((e_flags ^ state.last_eflags) & EF_TELEPORT_BIT) != 0 {
        state.teleport_time = context.time;
    }
    state.last_eflags = e_flags;
}

/// `botIsObserver` port.
pub fn bot_is_observer(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    if state.pm_type == PM_SPECTATOR {
        return true;
    }
    let stored = context
        .configstrings
        .get(&(544usize + state.client as usize))
        .cloned()
        .unwrap_or_default();
    let stored: String = stored.chars().take(1023).collect();
    crate::behavior::q3::ai_orders::game_atoi(&crate::behavior::q3::ai_orders::info_value_for_key(
        &stored, "t",
    )) == crate::behavior::q3::ai_orders::TEAM_SPECTATOR
}

/// `botIsDead` port.
pub fn bot_is_dead_state(state: &crate::behavior::q3::ai_state::BotState) -> bool {
    state.pm_type == PM_DEAD
}

/// `botUseKamikaze` port.
pub fn bot_use_kamikaze<H: CombatHost + super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::ai_orders::{
        bot_enemy_cube_carrier_visible, bot_enemy_flag_carrier_visible,
        bot_harvester_carrying_cubes, bot_team_cube_carrier_visible, bot_team_flag_carrier_visible,
        bot_visible_team_mates_and_enemies, GT_1FCTF, GT_CTF, GT_HARVESTER, GT_OBELISK, TEAM_RED,
    };
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if bot_inventory_value(state, BotInventory::KAMIKAZE as usize) <= 0
        || state.kamikaze_time > context.time
    {
        return;
    }
    state.kamikaze_time = f(context.time + f(0.2));
    let mode = context.deathmatch.gametype;
    if mode == GT_CTF || mode == GT_1FCTF {
        if carrying_objective(context, state) {
            return;
        }
        if carrier_within(
            context,
            state,
            bot_team_flag_carrier_visible(host, context, state),
            1024.0,
        ) {
            return;
        }
        if carrier_within(
            context,
            state,
            bot_enemy_flag_carrier_visible(host, context, state),
            1024.0,
        ) {
            context.library.actions.use_flag(state.client as usize);
            return;
        }
    } else if mode == GT_OBELISK {
        let goal = if crate::behavior::q3::ai_orders::bot_team(context, state) == TEAM_RED {
            context.deathmatch.blue_obelisk.clone()
        } else {
            context.deathmatch.red_obelisk.clone()
        };
        if goal_visible_within(host, state, &goal, f(1024.0 * f(0.9))) {
            context.library.actions.use_flag(state.client as usize);
            return;
        }
    } else if mode == GT_HARVESTER {
        if crate::behavior::q3::ai_orders::bot_harvester_carrying_cubes(
            context.deathmatch.gametype,
            bot_inventory_value(
                state,
                crate::behavior::q3::ai_definitions::BotInventory::REDCUBE as usize,
            ),
            bot_inventory_value(
                state,
                crate::behavior::q3::ai_definitions::BotInventory::BLUECUBE as usize,
            ),
        ) {
            return;
        }
        if carrier_within(
            context,
            state,
            bot_team_cube_carrier_visible(host, context, state),
            1024.0,
        ) {
            return;
        }
        if carrier_within(
            context,
            state,
            bot_enemy_cube_carrier_visible(host, context, state),
            1024.0,
        ) {
            context.library.actions.use_flag(state.client as usize);
            return;
        }
    }
    let visible = bot_visible_team_mates_and_enemies(host, context, state, 1024.0);
    if visible.0 > 2 && visible.0 > visible.1 + 1 {
        context.library.actions.use_flag(state.client as usize);
    }
}

/// `botUseInvulnerability` port.
pub fn bot_use_invulnerability<H: CombatHost + super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::ai_orders::{
        bot_enemy_cube_carrier_visible, bot_enemy_flag_carrier_visible,
        bot_harvester_carrying_cubes, GT_1FCTF, GT_CTF, GT_HARVESTER, GT_OBELISK, TEAM_RED,
    };
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if bot_inventory_value(state, BotInventory::INVULNERABILITY as usize) <= 0
        || state.invulnerability_time > context.time
    {
        return;
    }
    state.invulnerability_time = f(context.time + f(0.2));
    let mode = context.deathmatch.gametype;
    let red = crate::behavior::q3::ai_orders::bot_team(context, state) == TEAM_RED;
    if mode == GT_CTF || mode == GT_1FCTF {
        if carrying_objective(context, state)
            || bot_enemy_flag_carrier_visible(host, context, state) >= 0
        {
            return;
        }
        let goal = if red {
            context.deathmatch.ctf_blue_flag.clone()
        } else {
            context.deathmatch.ctf_red_flag.clone()
        };
        if goal_visible_within(host, state, &goal, 200.0) {
            context.library.actions.use_flag(state.client as usize);
        }
    } else if mode == GT_OBELISK {
        let goal = if red {
            context.deathmatch.blue_obelisk.clone()
        } else {
            context.deathmatch.red_obelisk.clone()
        };
        if goal_visible_within(host, state, &goal, 300.0) {
            context.library.actions.use_flag(state.client as usize);
        }
    } else if mode == GT_HARVESTER {
        if crate::behavior::q3::ai_orders::bot_harvester_carrying_cubes(
            context.deathmatch.gametype,
            bot_inventory_value(
                state,
                crate::behavior::q3::ai_definitions::BotInventory::REDCUBE as usize,
            ),
            bot_inventory_value(
                state,
                crate::behavior::q3::ai_definitions::BotInventory::BLUECUBE as usize,
            ),
        ) || bot_enemy_cube_carrier_visible(host, context, state) >= 0
        {
            return;
        }
        let goal = if red {
            context.deathmatch.blue_obelisk.clone()
        } else {
            context.deathmatch.red_obelisk.clone()
        };
        if goal_visible_within(host, state, &goal, 200.0) {
            context.library.actions.use_flag(state.client as usize);
        }
    }
}

/// `botBattleUseItems` port.
pub fn bot_battle_use_items<H: CombatHost + super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    if bot_inventory_value(state, BotInventory::HEALTH as usize) < 40
        && bot_inventory_value(state, BotInventory::TELEPORTER as usize) > 0
        && !carrying_objective(context, state)
    {
        context.library.actions.use_flag(state.client as usize);
    }
    if bot_inventory_value(state, BotInventory::HEALTH as usize) < 60
        && bot_inventory_value(state, BotInventory::MEDKIT as usize) > 0
    {
        context.library.actions.use_flag(state.client as usize);
    }
    if state.product == "missionpack" {
        bot_use_kamikaze(host, context, state);
        bot_use_invulnerability(host, context, state);
    }
}

/// `botCheckItemPickup` port.
pub fn bot_check_item_pickup(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    old_inventory: &[i32],
) {
    use crate::behavior::q3::ai_definitions::{
        BotInventory, BotLongTermGoal, BotTeamTaskPreference,
    };
    use crate::behavior::q3::ai_orders::{client_from_name, GT_1FCTF, GT_CTF, GT_TEAM};
    if state.product != "missionpack" || context.deathmatch.gametype <= GT_TEAM {
        return;
    }
    let picked = |index: usize| -> bool {
        let previous = old_inventory.get(index).copied().unwrap_or(0);
        previous == 0 && bot_inventory_value(state, index) >= 1
    };
    let mut offense: Option<bool> = None;
    if picked(BotInventory::KAMIKAZE as usize) || picked(BotInventory::INVULNERABILITY as usize) {
        offense = Some(true);
    }
    if bot_inventory_value(state, BotInventory::KAMIKAZE as usize) == 0
        && bot_inventory_value(state, BotInventory::INVULNERABILITY as usize) == 0
    {
        if picked(BotInventory::SCOUT as usize) || picked(BotInventory::GUARD as usize) {
            offense = Some(true);
        }
        if picked(BotInventory::DOUBLER as usize) || picked(BotInventory::AMMOREGEN as usize) {
            offense = Some(false);
        }
    }
    let Some(offense) = offense else {
        return;
    };
    let leader = client_from_name(context, &state.team_leader);
    let flags_at_base = (context.deathmatch.gametype != GT_CTF
        || (state.red_flag_status == 0 && state.blue_flag_status == 0))
        && (context.deathmatch.gametype != GT_1FCTF || state.neutral_flag_status == 0);
    if offense {
        if (state.team_task_preference & BotTeamTaskPreference::ATTACKER as i32) == 0 {
            if bot_team_leader_for(context, state) {
                crate::behavior::q3::ai_team::bot_voice_chat(
                    context,
                    state,
                    leader,
                    "wantonoffense",
                );
            } else if context.cvar("g_spSkill").integer_value <= 3 {
                if state.ltg_type != BotLongTermGoal::GETFLAG as i32
                    && state.ltg_type != BotLongTermGoal::ATTACKENEMYBASE as i32
                    && state.ltg_type != BotLongTermGoal::HARVEST as i32
                    && flags_at_base
                {
                    crate::behavior::q3::ai_team::bot_voice_chat(
                        context,
                        state,
                        leader,
                        "wantonoffense",
                    );
                }
                state.team_task_preference |= BotTeamTaskPreference::ATTACKER as i32;
            }
        }
        state.team_task_preference &= !(BotTeamTaskPreference::DEFENDER as i32);
    } else {
        if (state.team_task_preference & BotTeamTaskPreference::DEFENDER as i32) == 0 {
            if bot_team_leader_for(context, state) {
                crate::behavior::q3::ai_team::bot_voice_chat(context, state, -1, "wantondefense");
            } else if context.cvar("g_spSkill").integer_value <= 3
                && state.ltg_type != BotLongTermGoal::DEFENDKEYAREA as i32
                && flags_at_base
            {
                crate::behavior::q3::ai_team::bot_voice_chat(context, state, -1, "wantondefense");
            }
            state.team_task_preference |= BotTeamTaskPreference::DEFENDER as i32;
        }
        state.team_task_preference &= !(BotTeamTaskPreference::ATTACKER as i32);
    }
}

/// `botCheckConsoleMessages` port.
pub fn bot_check_console_messages(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let bot_name = crate::behavior::q3::ai_orders::client_name(context, state.client, 144);
    loop {
        let Some(message) = context.library.chat.next_console_message(state.cs as usize) else {
            break;
        };
        if context.library.chat.num_console_messages(state.cs as usize) < 10
            && message.type_ == 1
            && (message.time as f64) > f(context.time - f(1.0 + context.random()))
        {
            break;
        }
        let mut offset = 0usize;
        if message.type_ == 1 {
            if let Some(m) = context.library.chat.find_match(&message.message, 128) {
                if let crate::behavior::library::chat::ChatCapture::Present { offset: o, .. } =
                    m.variables[2]
                {
                    offset = o as usize;
                }
            }
        }
        let synonym_context = crate::behavior::q3::ai_orders::bot_synonym_context(
            context.deathmatch.gametype,
            state.product == "missionpack",
            crate::behavior::q3::ai_orders::bot_team(context, state)
                == crate::behavior::q3::ai_orders::TEAM_RED,
        );
        let raw = &message.message;
        let tail: String = raw.chars().skip(offset).collect();
        let tail = unify_white_spaces(&tail);
        let text = format!(
            "{}{}",
            raw.chars().take(offset).collect::<String>(),
            context
                .library
                .chat
                .replace_synonyms(&tail, synonym_context as u32)
        );
        let congestion = crate::behavior::q3::ai_command::bot_match_message(context, state, &text);
        if !congestion && message.type_ == 1 && context.cvar("bot_nochat").integer_value == 0 {
            let matched = context.library.chat.find_match(&text, 128);
            if matched.is_none() || ((matched.as_ref().expect("match").subtype & 32768) != 0) {
                context
                    .library
                    .chat
                    .remove_console_message(state.cs as usize, message.handle);
                continue;
            }
            let matched = matched.unwrap();
            let net_name = context.library.chat.match_variable(&matched, 0, 36);
            let body = unify_white_spaces(&context.library.chat.match_variable(&matched, 2, 0));
            if state.client == crate::behavior::q3::ai_orders::client_from_name(context, &net_name)
            {
                context
                    .library
                    .chat
                    .remove_console_message(state.cs as usize, message.handle);
                continue;
            }
            context.cvar("bot_testrchat").update_from(None);
            if context.cvar("bot_testrchat").integer_value != 0 {
                context
                    .library
                    .variables
                    .borrow_mut()
                    .set("bot_testrchat", "1");
                let mut vars: [Option<crate::behavior::library::chat::ChatTextSource<'_>>; 8] =
                    [None, None, None, None, None, None, None, None];
                vars[6] = Some(crate::behavior::library::chat::ChatTextSource::Text(
                    &bot_name,
                ));
                vars[7] = Some(crate::behavior::library::chat::ChatTextSource::Text(
                    &net_name,
                ));
                let replied = context.library.chat.reply_chat(
                    state.cs as usize,
                    &crate::behavior::library::chat::ChatTextSource::Text(&body),
                    16,
                    0,
                    vars,
                );
                let _ = replied;
            } else if state.ai_node != Some(crate::behavior::q3::ai_state::AiNode::Stand)
                && crate::behavior::q3::ai_chat::bot_valid_chat_position_inventory(
                    bot_is_dead(state.pm_type),
                    &state.inventory,
                )
                && !crate::behavior::q3::ai_orders::team_play_is_on(context.deathmatch.gametype)
            {
                let reply_chance = crate::behavior::q3::ai_chat::bot_characteristic(
                    context,
                    state,
                    crate::behavior::q3::ai_definitions::BotCharacteristic::CHAT_REPLY as i32,
                );
                if context.random() < f(1.5 / ((context.num_bots + 1) as f64))
                    && context.random() < reply_chance
                {
                    let mut vars: [Option<crate::behavior::library::chat::ChatTextSource<'_>>; 8] =
                        [None, None, None, None, None, None, None, None];
                    vars[6] = Some(crate::behavior::library::chat::ChatTextSource::Text(
                        &bot_name,
                    ));
                    vars[7] = Some(crate::behavior::library::chat::ChatTextSource::Text(
                        &net_name,
                    ));
                    if context.library.chat.reply_chat(
                        state.cs as usize,
                        &crate::behavior::library::chat::ChatTextSource::Text(&body),
                        16,
                        0,
                        vars,
                    ) {
                        context
                            .library
                            .chat
                            .remove_console_message(state.cs as usize, message.handle);
                        state.stand_time = f(context.time
                            + crate::behavior::q3::ai_chat::bot_chat_time(context, state) as f64);
                        // TS also calls aiEnterStand (node switch via
                        // DecisionHost); staged with the world host.
                        break;
                    }
                }
            }
        }
        context
            .library
            .chat
            .remove_console_message(state.cs as usize, message.handle);
    }
}

fn unify_white_spaces(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `botGoCamp`.
pub fn bot_go_camp(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    goal: &crate::behavior::q3::ai_state::BotGoalState,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    state.decisionmaker = state.client;
    state.team_message_time = 0.0;
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::CAMP as i32;
    state.team_goal.copy_from(goal);
    let camper = crate::behavior::q3::ai_chat::bot_characteristic(
        context,
        state,
        crate::behavior::q3::ai_definitions::BotCharacteristic::CAMPER as i32,
    );
    state.team_goal_time = if camper > f(0.99) {
        f(context.time + 99999.0)
    } else {
        f(f(context.time + 120.0) + f(180.0 * camper) + f(context.random() * 15.0))
    };
    state.camp_time = context.time;
    state.teammate = 0;
    state.arrive_time = 1.0;
}

/// `botWantsToCamp`.
pub fn bot_wants_to_camp<H: super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    use crate::behavior::q3::ai_definitions::{BotCharacteristic, BotInventory, BotLongTermGoal};
    let camper = crate::behavior::q3::ai_chat::bot_characteristic(
        context,
        state,
        BotCharacteristic::CAMPER as i32,
    );
    if camper < f(0.1) {
        return false;
    }
    if [
        BotLongTermGoal::TEAMHELP as i32,
        BotLongTermGoal::TEAMACCOMPANY as i32,
        BotLongTermGoal::DEFENDKEYAREA as i32,
        BotLongTermGoal::GETFLAG as i32,
        BotLongTermGoal::RUSHBASE as i32,
        BotLongTermGoal::CAMP as i32,
        BotLongTermGoal::CAMPORDER as i32,
        BotLongTermGoal::PATROL as i32,
    ]
    .contains(&state.ltg_type)
    {
        return false;
    }
    if state.camp_time > f(f(context.time - 60.0) + f(300.0 * f(1.0 - camper))) {
        return false;
    }
    if context.random() > camper {
        state.camp_time = context.time;
        return false;
    }
    if knowledge.aggression(state) < 50 {
        return false;
    }
    if (bot_inventory_value(state, BotInventory::ROCKETLAUNCHER as usize) <= 0
        || bot_inventory_value(state, 0) != 0)
        && (bot_inventory_value(state, BotInventory::RAILGUN as usize) <= 0
            || bot_inventory_value(state, BotInventory::SLUGS as usize) < 10)
        && (bot_inventory_value(state, BotInventory::BFG10K as usize) <= 0
            || bot_inventory_value(state, BotInventory::BFGAMMO as usize) < 10)
    {
        return false;
    }
    let mut best_time = 99999i32;
    let mut best_goal: Option<crate::behavior::q3::ai_state::BotGoalState> = None;
    let mut index = 0i32;
    loop {
        let Some((next, spot)) = context.library.goals.get_next_camp_spot_goal(index, None) else {
            break;
        };
        index = next;
        let time = host.travel_time(
            state,
            spot.area,
            crate::behavior::q3::ai_navigation::TRAVEL_FLAGS_DEFAULT,
        );
        if time != 0 && time < best_time {
            best_time = time;
            best_goal = Some(crate::behavior::q3::ai_state::BotGoalState {
                origin: spot.origin,
                area: spot.area,
                mins: spot.mins,
                maxs: spot.maxs,
                entity: spot.entity,
                number: spot.number,
                flags: spot.flags,
                item_info: spot.item_info,
            });
        }
    }
    if best_time > 150 {
        return false;
    }
    let Some(goal) = best_goal else {
        return false;
    };
    bot_go_camp(context, state, &goal);
    state.ordered = false;
    true
}

/// `botWantsToChase`.
pub fn bot_wants_to_chase(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    use crate::behavior::q3::ai_orders::{GT_1FCTF, GT_CTF, GT_OBELISK};
    if carrying_objective(context, state) {
        return false;
    }
    let mode = context.game_type();
    if (mode == GT_CTF || (state.product == "missionpack" && mode == GT_1FCTF))
        && entity_carries_flag(
            &bot_entity_info(context, state.enemy),
            state.product == "missionpack",
        )
    {
        return true;
    }
    if state.product == "missionpack"
        && mode == GT_OBELISK
        && state.ltg_type == BotLongTermGoal::ATTACKENEMYBASE as i32
        && (state.enemy != context.deathmatch.red_obelisk.entity
            || state.enemy != context.deathmatch.blue_obelisk.entity)
    {
        return false;
    }
    state.ltg_type != BotLongTermGoal::GETFLAG as i32 && knowledge.aggression(state) > 50
}

/// `botAggression` port.
pub fn bot_aggression(
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
    state: &crate::behavior::q3::ai_state::BotState,
) -> f64 {
    knowledge.aggression(state) as f64
}

/// `botFeelingBad` port on live state (pure helper above stays per UNKNOWN docs).
pub fn bot_feeling_bad_for(
    state: &crate::behavior::q3::ai_state::BotState,
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) -> i32 {
    let t = knowledge.tactics_for(state.weapon_num);
    bot_feeling_bad(
        t.melee,
        bot_inventory_value(
            state,
            crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        ),
        t.weakness,
    )
}

/// `botCheckAttack` port. Returns whether the caller should
/// issue `actions.attack(state.client)`; the ATTACKED flag
/// toggle happens here either way, matching TS.
pub fn bot_check_attack<H: CombatHost>(
    host: &H,
    state: &mut crate::behavior::q3::ai_state::BotState,
    weapon: &crate::behavior::library::weapons::WeaponInfo,
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    const MASK_SHOT: i32 = CONTENT_SOLID | 0x2000000 | 0x4000000;
    const WEAPON_FIRE_RELEASED: i32 = 1;
    const DAMAGE_TYPE_RADIAL: i32 = 2;
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    let attack_entity = state.enemy;
    let info = host.entity_info(attack_entity);
    if attack_entity >= 64
        && host.missionpack()
        && (info.number == host.obelisk_goal(true) || info.number == host.obelisk_goal(false))
        && host.entity_activator_frame(info.number) == 2
    {
        return false;
    }
    let reaction_time = host.characteristic(state, BotCharacteristic::REACTIONTIME as i32);
    let time = host.time();
    if state.enemy_sight_time > f(time - reaction_time)
        || state.teleport_time > f(time - reaction_time)
    {
        return false;
    }
    if state.weapon_change_time > f(time - f(0.1)) || state.fire_throttle_wait_time > time {
        return false;
    }
    let throttle = host.characteristic(state, BotCharacteristic::FIRETHROTTLE as i32);
    if state.fire_throttle_shoot_time < time {
        if host.random() > throttle {
            state.fire_throttle_wait_time = f(time + throttle);
            state.fire_throttle_shoot_time = 0.0;
        } else {
            state.fire_throttle_shoot_time = f(f(time + 1.0) - throttle);
            state.fire_throttle_wait_time = 0.0;
        }
    }
    let direction = sub3(state.aim_target, state.eye);
    let distance = dot3(direction, direction) as f64;
    if let Some(maximum_range) = knowledge.tactics_for(state.weapon_num).maximum_range {
        if distance > maximum_range * maximum_range {
            return false;
        }
    }
    if !in_field_of_vision(
        &state.viewangles,
        if distance < 100.0 * 100.0 {
            120.0
        } else {
            50.0
        },
        &vector_to_angles(direction),
    ) {
        return false;
    }
    let sight_trace = host.trace(
        state.eye,
        state.aim_target,
        state.client,
        CONTENT_SOLID | CONTENT_PLAYERCLIP,
    );
    if sight_trace.fraction < 1.0 && sight_trace.entity_num != attack_entity {
        return false;
    }
    let axes = quake_core::math::qvm_angle_vectors(state.viewangles);
    let mut start = add3(
        state.origin,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: host.viewheight(state) as f32,
        },
    );
    start = Vec3 {
        x: (start.x as f64
            + f(f(axes.forward.x as f64 * weapon.offset.x as f64)
                + f(axes.right.x as f64 * weapon.offset.y as f64))) as f32,
        y: (start.y as f64
            + f(f(axes.forward.y as f64 * weapon.offset.x as f64)
                + f(axes.right.y as f64 * weapon.offset.y as f64))) as f32,
        z: (start.z as f64
            + f(f(f(axes.forward.z as f64 * weapon.offset.x as f64)
                + f(axes.right.z as f64 * weapon.offset.y as f64))
                + weapon.offset.z as f64)) as f32,
    };
    let end = add3(start, scale3(axes.forward, 1000.0));
    start = add3(start, scale3(axes.forward, -12.0));
    let trace = host.box_trace(
        start,
        end,
        state.entity_num,
        MASK_SHOT,
        Vec3 {
            x: -8.0,
            y: -8.0,
            z: -8.0,
        },
        Vec3 {
            x: 8.0,
            y: 8.0,
            z: 8.0,
        },
    );
    if trace.entity_num > 0
        && trace.entity_num <= 64
        && trace.entity_num != attack_entity
        && host.entity_same_team(trace.entity_num)
    {
        return false;
    }
    let proj = &weapon.projectile_info;
    if (trace.entity_num != attack_entity || attack_entity >= 64)
        && (proj.damage_type & DAMAGE_TYPE_RADIAL) != 0
    {
        if f(trace.fraction as f64 * 1000.0) < proj.radius
            && f(f(proj.damage as f64 - f(f(0.5 * trace.fraction as f64) * 1000.0)) * 0.5) > 0.0
        {
            return false;
        }
    }
    let attack = (weapon.flags & WEAPON_FIRE_RELEASED) == 0
        || (state.flags & crate::behavior::q3::ai_definitions::BotFlag::ATTACKED as i32) != 0;
    state.flags ^= crate::behavior::q3::ai_definitions::BotFlag::ATTACKED as i32;
    attack
}

/// Player-state probes for `updateQ3BotInventory` /
/// `botUpdateInventory` (`bots/behavior/q3/ai-combat.ts`).
pub trait PlayerStateHost {
    fn player_armor(&self) -> i32;
    fn player_weapons(&self) -> i32;
    fn player_ammo(&self, weapon: i32) -> i32;
    fn player_health(&self) -> i32;
    fn holdable_model(&self) -> i32;
    fn active_powerups(&self) -> i32;
    fn persistent_model(&self) -> i32;
    fn persistant3_is_red(&self) -> bool;
    fn player_generic1(&self) -> i32;
    fn player_eflags(&self) -> i32 {
        0
    }
}

const MODEL_TELEPORTER: i32 = 26;
const MODEL_MEDKIT: i32 = 27;
const MODEL_KAMIKAZE: i32 = 36;
const MODEL_PORTAL: i32 = 37;
const MODEL_INVULNERABILITY: i32 = 38;
const MODEL_SCOUT: i32 = 42;
const MODEL_GUARD: i32 = 43;
const MODEL_DOUBLER: i32 = 44;
const MODEL_AMMOREGEN: i32 = 45;
const PW_BATTLESUIT: i32 = 1 << 2;
const PW_HASTE: i32 = 1 << 3;
const PW_REGEN: i32 = 1 << 5;
const PW_FLIGHT: i32 = 1 << 6;

/// `updateQ3BotWeaponInventory` port.
pub fn update_q3_bot_weapon_inventory<F, G>(
    state: &mut crate::behavior::q3::ai_state::BotState,
    owned: F,
    ammo: G,
) where
    F: Fn(i32) -> bool,
    G: Fn(i32) -> i32,
{
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::arsenal_knowledge::*;
    let pairs: [(usize, i32); 13] = [
        (BotInventory::GAUNTLET as usize, WP_GAUNTLET),
        (BotInventory::SHOTGUN as usize, WP_SHOTGUN),
        (BotInventory::MACHINEGUN as usize, WP_MACHINEGUN),
        (BotInventory::GRENADELAUNCHER as usize, WP_GRENADE_LAUNCHER),
        (BotInventory::ROCKETLAUNCHER as usize, WP_ROCKET_LAUNCHER),
        (BotInventory::LIGHTNING as usize, WP_LIGHTNING),
        (BotInventory::RAILGUN as usize, WP_RAILGUN),
        (BotInventory::PLASMAGUN as usize, WP_PLASMAGUN),
        (BotInventory::BFG10K as usize, WP_BFG),
        (BotInventory::GRAPPLINGHOOK as usize, WP_GRAPPLING_HOOK),
        (BotInventory::NAILGUN as usize, WP_NAILGUN),
        (BotInventory::PROXLAUNCHER as usize, WP_PROX_LAUNCHER),
        (BotInventory::CHAINGUN as usize, WP_CHAINGUN),
    ];
    for (index, weapon) in pairs {
        if state.product == "baseq3" && weapon > WP_GRAPPLING_HOOK {
            continue;
        }
        state.set_inventory(index, i32::from(owned(weapon)));
    }
    let ammo_pairs: [(usize, i32); 11] = [
        (BotInventory::SHELLS as usize, WP_SHOTGUN),
        (BotInventory::BULLETS as usize, WP_MACHINEGUN),
        (BotInventory::GRENADES as usize, WP_GRENADE_LAUNCHER),
        (BotInventory::CELLS as usize, WP_PLASMAGUN),
        (BotInventory::LIGHTNINGAMMO as usize, WP_LIGHTNING),
        (BotInventory::ROCKETS as usize, WP_ROCKET_LAUNCHER),
        (BotInventory::SLUGS as usize, WP_RAILGUN),
        (BotInventory::BFGAMMO as usize, WP_BFG),
        (BotInventory::NAILS as usize, WP_NAILGUN),
        (BotInventory::MINES as usize, WP_PROX_LAUNCHER),
        (BotInventory::BELT as usize, WP_CHAINGUN),
    ];
    for (index, weapon) in ammo_pairs {
        if state.product == "baseq3" && weapon > WP_GRAPPLING_HOOK {
            continue;
        }
        state.set_inventory(index, ammo(weapon));
    }
}

/// `updateQ3BotItemInventory` port.
pub fn update_q3_bot_item_inventory<H: PlayerStateHost>(
    state: &mut crate::behavior::q3::ai_state::BotState,
    host: &H,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    state.set_inventory(BotInventory::HEALTH as usize, host.player_health());
    let holdable: [(usize, i32); 5] = [
        (BotInventory::TELEPORTER as usize, MODEL_TELEPORTER),
        (BotInventory::MEDKIT as usize, MODEL_MEDKIT),
        (BotInventory::KAMIKAZE as usize, MODEL_KAMIKAZE),
        (BotInventory::PORTAL as usize, MODEL_PORTAL),
        (
            BotInventory::INVULNERABILITY as usize,
            MODEL_INVULNERABILITY,
        ),
    ];
    for (index, model) in holdable {
        if state.product == "baseq3" && index > BotInventory::MEDKIT as usize {
            continue;
        }
        state.set_inventory(index, i32::from(host.holdable_model() == model));
    }
    let powerups: [(usize, i32); 9] = [
        (BotInventory::QUAD as usize, PW_QUAD),
        (BotInventory::ENVIRONMENTSUIT as usize, PW_BATTLESUIT),
        (BotInventory::HASTE as usize, PW_HASTE),
        (BotInventory::INVISIBILITY as usize, PW_INVIS),
        (BotInventory::REGEN as usize, PW_REGEN),
        (BotInventory::FLIGHT as usize, PW_FLIGHT),
        (BotInventory::REDFLAG as usize, PW_REDFLAG),
        (BotInventory::BLUEFLAG as usize, PW_BLUEFLAG),
        (BotInventory::NEUTRALFLAG as usize, PW_NEUTRALFLAG),
    ];
    for (index, powerup) in powerups {
        if state.product == "baseq3" && powerup == PW_NEUTRALFLAG {
            continue;
        }
        state.set_inventory(index, i32::from((host.active_powerups() & powerup) != 0));
    }
    if state.product == "missionpack" {
        let persistent: [(usize, i32); 4] = [
            (BotInventory::SCOUT as usize, MODEL_SCOUT),
            (BotInventory::GUARD as usize, MODEL_GUARD),
            (BotInventory::DOUBLER as usize, MODEL_DOUBLER),
            (BotInventory::AMMOREGEN as usize, MODEL_AMMOREGEN),
        ];
        for (index, model) in persistent {
            state.set_inventory(index, i32::from(host.persistent_model() == model));
        }
        let red = host.persistant3_is_red();
        state.set_inventory(
            BotInventory::REDCUBE as usize,
            if red { host.player_generic1() } else { 0 },
        );
        state.set_inventory(
            BotInventory::BLUECUBE as usize,
            if red { 0 } else { host.player_generic1() },
        );
    }
}

/// `updateQ3BotInventory` port.
pub fn update_q3_bot_inventory<H: PlayerStateHost>(
    state: &mut crate::behavior::q3::ai_state::BotState,
    host: &H,
) {
    use crate::behavior::q3::ai_definitions::BotInventory;
    state.set_inventory(BotInventory::ARMOR as usize, host.player_armor());
    let weapons = host.player_weapons();
    update_q3_bot_weapon_inventory(
        state,
        |weapon| (weapons & (1 << weapon)) != 0,
        |weapon| host.player_ammo(weapon),
    );
    update_q3_bot_item_inventory(state, host);
}

/// `botUpdateInventory` port.
pub fn bot_update_inventory<H: PlayerStateHost>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    host: &H,
) {
    let old_inventory = state.inventory.clone();
    update_q3_bot_inventory(state, host);
    bot_check_item_pickup(context, state, &old_inventory);
}

#[cfg(test)]
mod tests;

pub const PM_FREEZE: i32 = 4;
pub const PM_INTERMISSION: i32 = 5;
pub const ET_MISSILE: i32 = 3;
pub const ET_EVENTS: i32 = 13;
pub const EV_EVENT_BITS: i32 = 0x300;
pub const EV_PLAYER_TELEPORT_IN: i32 = 42;
pub const EV_GENERAL_SOUND: i32 = 45;
pub const EV_GLOBAL_SOUND: i32 = 46;
pub const EV_GLOBAL_TEAM_SOUND: i32 = 47;
pub const EV_OBITUARY: i32 = 60;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
pub const GTS_RED_CAPTURE: i32 = 0;
pub const GTS_BLUE_CAPTURE: i32 = 1;
pub const GTS_RED_RETURN: i32 = 2;
pub const GTS_BLUE_RETURN: i32 = 3;
pub const GTS_RED_TAKEN: i32 = 4;
pub const GTS_BLUE_TAKEN: i32 = 5;

/// `EntityState` subset used by the event/snapshot scans
/// (`bots/behavior/q3/ai-combat.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BotEventEntity {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub event: i32,
    pub event_parm: i32,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub generic1: i32,
    pub weapon: i32,
    pub pos_base: Vec3,
    pub origin: Vec3,
}

/// World probes for `botCheckEvents`/`botCheckSnapshot`.
pub trait EventHost {
    fn entity_event_time(&self, entity: i32) -> i32;
    fn entity_powerups(&self, entity: i32) -> i32;
    fn entity_same_team(&self, entity: i32) -> bool;
    fn bot_team(&self, state: &crate::behavior::q3::ai_state::BotState) -> i32;
    fn engine_print(&self, text: &str);
    fn intermission_time(&self) -> f64;
}

/// Snapshot source for `botCheckSnapshot` (`getSnapshotEntity`
/// + `getEntityState` + `curPs` external event probes).
pub trait SnapshotHost {
    fn snapshot_entities(&self, client: i32) -> Vec<BotEventEntity>;
    fn self_entity(&self, client: i32) -> Option<BotEventEntity>;
    fn external_event(&self, client: i32) -> (i32, i32);
}

/// `botIntermission` port.
pub fn bot_intermission<H: EventHost>(
    host: &H,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    host.intermission_time() != 0.0
        || state.pm_type == PM_FREEZE
        || state.pm_type == PM_INTERMISSION
}

/// `botAimAtEnemy` port (navigation prediction via `CombatHost`
/// probes, defaulting to origin aim; core aim/shots walk matches TS).
pub fn bot_aim_at_enemy<H: CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    weapon: &crate::behavior::library::weapons::WeaponInfo,
    knowledge: &crate::behavior::q3::arsenal_knowledge::BotArsenalKnowledge,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    const MASK_SHOT: i32 = CONTENT_SOLID | 0x2000000 | 0x4000000;
    const DAMAGE_TYPE_RADIAL: i32 = 2;
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    if state.enemy < 0 {
        return;
    }
    if state.enemy >= 64 {
        let info = bot_entity_info(context, state.enemy);
        let target = if state.product == "missionpack"
            && (state.enemy == context.deathmatch.red_obelisk.entity
                || state.enemy == context.deathmatch.blue_obelisk.entity)
        {
            add3(
                info.origin,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 32.0,
                },
            )
        } else {
            info.origin
        };
        state.ideal_viewangles = vector_to_angles(sub3(target, state.eye));
        state.aim_target = target;
        return;
    }
    let mut aim_skill = crate::behavior::q3::ai_chat::bot_characteristic(
        context,
        state,
        BotCharacteristic::AIM_SKILL as i32,
    );
    let mut aim_accuracy = crate::behavior::q3::ai_chat::bot_characteristic(
        context,
        state,
        BotCharacteristic::AIM_ACCURACY as i32,
    );
    if aim_skill > f(0.95) {
        let reaction_time = f(0.5
            * crate::behavior::q3::ai_chat::bot_characteristic(
                context,
                state,
                BotCharacteristic::REACTIONTIME as i32,
            ));
        if state.enemy_sight_time > f(context.time - reaction_time)
            || state.teleport_time > f(context.time - reaction_time)
        {
            return;
        }
    }
    let tactics = knowledge.tactics_for(state.weapon_num);
    // `aim_accuracy`/`aim_skill` tactics indexes are optional
    // characteristic overrides in TS.
    if let Some(index) = tactics.aim_accuracy {
        aim_accuracy = crate::behavior::q3::ai_chat::bot_characteristic(context, state, index);
    }
    if let Some(index) = tactics.aim_skill {
        aim_skill = crate::behavior::q3::ai_chat::bot_characteristic(context, state, index);
    }
    if aim_accuracy <= 0.0 {
        aim_accuracy = f(0.0001);
    }
    let mut info = bot_entity_info(context, state.enemy);
    if entity_is_invisible(&info, state.product == "missionpack") && host.random() > f(0.1) {
        aim_accuracy = f(aim_accuracy * f(0.4));
    }
    let velocity = scale3(
        sub3(info.origin, info.last_visible_origin),
        if info.update_interval != 0.0 {
            (1.0 / info.update_interval) as f32
        } else {
            0.0
        },
    );
    if state.enemy_position_time < context.time {
        state.enemy_position_time = f(context.time + 0.5);
        state.enemy_velocity = velocity;
        state.enemy_origin = info.origin;
    }
    let movement = sub3(info.origin, state.enemy_origin);
    if aim_skill < f(0.9)
        && (dot3(movement, movement) as f64) > 48.0 * 48.0
        && (dot3(state.enemy_velocity, velocity) as f64) < 0.0
    {
        aim_accuracy = f(aim_accuracy * f(0.7));
    }
    let visible = qvm_float_to_int(bot_entity_visible(
        host,
        state.entity_num,
        state.eye,
        state.viewangles,
        360.0,
        state.enemy,
    )) != 0;
    let mut best_origin: Vec3;
    if visible {
        best_origin = add3(
            info.origin,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 8.0,
            },
        );
        let mut start = add3(
            add3(
                state.origin,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: host.viewheight(state) as f32,
                },
            ),
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: weapon.offset.z,
            },
        );
        let mut trace = host.box_trace(
            start,
            best_origin,
            state.entity_num,
            MASK_SHOT,
            Vec3 {
                x: -4.0,
                y: -4.0,
                z: -4.0,
            },
            Vec3 {
                x: 4.0,
                y: 4.0,
                z: 4.0,
            },
        );
        if trace.fraction <= 1.0 && trace.entity_num != info.number {
            best_origin = add3(
                best_origin,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 16.0,
                },
            );
        }
        if weapon.speed != 0.0 {
            let distance = length3(sub3(best_origin, state.origin)) as f64;
            if !(distance > 100.0 && (dot3(movement, movement) as f64) < 32.0 * 32.0) {
                if aim_skill > f(0.8) && state.weapon_state == 0 {
                    if let Some(end) = host.predict_client_movement(
                        crate::behavior::q3::navigation::BotMovementPrediction {
                            entity_num: state.enemy,
                            origin: add3(
                                info.origin,
                                Vec3 {
                                    x: 0.0,
                                    y: 0.0,
                                    z: 1.0,
                                },
                            ),
                            presence: 4,
                            on_ground: false,
                            velocity,
                            command_move: Vec3 {
                                x: 0.0,
                                y: 0.0,
                                z: 0.0,
                            },
                            command_frames: 0,
                            max_frames: qvm_float_to_int(
                                f(
                                    f((length3(sub3(info.origin, state.origin)) as f64)
                                        * 10.0)
                                        / weapon.speed,
                                ),
                            ),
                            frame_time: f(0.1),
                            stop_events: 0,
                            stop_area: 0,
                            hit_box: None,
                            visualize: false,
                        },
                    ) {
                        best_origin = end;
                    }
                } else if aim_skill > f(0.4) {
                    let displacement = sub3(info.origin, info.last_visible_origin);
                    let horizontal = Vec3 {
                        x: displacement.x,
                        y: displacement.y,
                        z: 0.0,
                    };
                    let speed = f(length3(horizontal) as f64 / info.update_interval);
                    best_origin = add3(
                        info.origin,
                        scale3(
                            quake_core::math::normalize3(horizontal),
                            f(
                                f(length3(sub3(info.origin, state.origin)) as f64 / weapon.speed)
                                    * speed,
                            ) as f32,
                        ),
                    );
                }
            }
        }
        if aim_skill > f(0.6)
            && (weapon.projectile_info.damage_type & DAMAGE_TYPE_RADIAL) != 0
            && info.origin.z < f(state.origin.z as f64 + 16.0) as f32
        {
            trace = host.trace(
                info.origin,
                add3(
                    info.origin,
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: -64.0,
                    },
                ),
                info.number,
                MASK_SHOT,
            );
            let ground_target = Vec3 {
                x: best_origin.x,
                y: best_origin.y,
                z: if trace.solidity != "clear" {
                    info.origin.z - 16.0
                } else {
                    trace.end.z - 8.0
                },
            };
            trace = host.trace(start, ground_target, state.entity_num, MASK_SHOT);
            let ground_delta = sub3(trace.end, ground_target);
            let self_delta = sub3(trace.end, start);
            if f((trace.end.z - ground_target.z) as f64).abs() < 50.0
                && (dot3(ground_delta, ground_delta) as f64) < 60.0 * 60.0
                && (dot3(self_delta, self_delta) as f64) > 100.0 * 100.0
            {
                trace = host.trace(
                    add3(
                        trace.end,
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    ),
                    info.origin,
                    info.number,
                    MASK_SHOT,
                );
                if trace.fraction >= 1.0 {
                    best_origin = ground_target;
                }
            }
        }
        best_origin = Vec3 {
            x: best_origin.x + f(f(20.0 * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
            y: best_origin.y + f(f(20.0 * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
            z: best_origin.z + f(f(10.0 * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
        };
    } else {
        best_origin = add3(
            state.last_enemy_origin,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 8.0,
            },
        );
        if aim_skill > 0.5 && tactics.predict_occluded_splash {
            let mut goal = crate::behavior::library::goals::BotGoal::blank();
            goal.entity = state.client;
            goal.area = state.area_num;
            goal.origin = state.eye;
            goal.mins = Vec3 {
                x: -8.0,
                y: -8.0,
                z: -8.0,
            };
            goal.maxs = Vec3 {
                x: 8.0,
                y: 8.0,
                z: 8.0,
            };
            if let Some(target) = host.predict_visible_position(
                state.last_enemy_origin,
                state.last_enemy_area_num,
                goal,
                crate::behavior::q3::travel::travel_flags::DEFAULT,
            ) {
                let direction = sub3(target, state.eye);
                if (dot3(direction, direction) as f64) > 80.0 * 80.0 {
                    best_origin = add3(
                        target,
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: -20.0,
                        },
                    );
                }
            }
            aim_accuracy = 1.0;
        }
    }
    info = bot_entity_info(context, state.enemy);
    let _ = info;
    state.aim_target = if visible {
        host.trace(state.eye, best_origin, state.entity_num, MASK_SHOT)
            .end
    } else {
        best_origin
    };
    let mut direction = sub3(best_origin, state.eye);
    if tactics.close_range_aim_penalty {
        aim_accuracy = f(aim_accuracy
            * f(f(0.6) + f(f((length3(direction) as f64).min(150.0) / 150.0) * f(0.4))));
    }
    if aim_accuracy < f(0.8) {
        direction = quake_core::math::normalize3(direction);
        direction = Vec3 {
            x: direction.x + f(f(f(0.3) * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
            y: direction.y + f(f(f(0.3) * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
            z: direction.z + f(f(f(0.3) * host.crandom()) * f(1.0 - aim_accuracy)) as f32,
        };
    }
    let angles = vector_to_angles(direction);
    fn qmod(v: f64) -> f64 {
        (v % 360.0 + 360.0) % 360.0
    }
    state.ideal_viewangles = Vec3 {
        x: qmod(f(angles.x as f64
            + f(
                f(f(6.0 * weapon.vertical_spread) * host.crandom()) * f(1.0 - aim_accuracy)
            ))) as f32,
        y: qmod(f(angles.y as f64
            + f(
                f(f(6.0 * weapon.horizontal_spread) * host.crandom()) * f(1.0 - aim_accuracy)
            ))) as f32,
        z: angles.z,
    };
    if context.cvar("bot_challenge").integer_value != 0
        && aim_accuracy > f(0.9)
        && state.enemy_sight_time < f(context.time - 1.0)
    {
        if state.ideal_viewangles.x > 180.0 {
            state.ideal_viewangles.x = f(state.ideal_viewangles.x as f64 - 360.0) as f32;
        }
        state.viewangles = state.ideal_viewangles;
        context
            .library
            .actions
            .view(state.client as usize, state.viewangles);
    }
}

// ---------------------------------------------------------------------------
// World-probe dispatch for combat (`ai-combat.ts` probes): unified
// `CombatHost` + `EventHost` bound so combat decisions (enemy finding,
// visibility, event/snapshot checks) dispatch over one host.
// ---------------------------------------------------------------------------

/// Unified combat world probe: combat + event/snapshot behavior kernels
/// share one host surface.
pub trait BotCombatProbe: CombatHost + EventHost {
}

impl<T> BotCombatProbe for T where T: CombatHost + EventHost {}

/// Probed `botEntityVisible` convenience (trace dispatch already lives in
/// `bot_entity_visible`; this is the named probe entry).
pub fn bot_entity_visible_probed<H: BotCombatProbe>(
    host: &H,
    viewer: i32,
    eye: Vec3,
    viewangles: Vec3,
    fov: f64,
    entity: i32,
) -> f64 {
    bot_entity_visible(host, viewer, eye, viewangles, fov, entity)
}

/// Probed `botFindEnemy` convenience (dispatches over `BotCombatProbe`).
pub fn bot_find_enemy_probed<H: BotCombatProbe>(
    host: &H,
    state: &mut crate::behavior::q3::ai_state::BotState,
    current_enemy: i32,
) -> bool {
    bot_find_enemy(host, state, current_enemy)
}

/// Observations dispatch: `BotEntityObservations` is the sensory history
/// (`observations.ts`); combat probes read it via `bot_entity_info`, not
/// the host, so capture/restore already lives in `observations.rs` and
/// `ai_context.rs`. This re-export is the dispatch point for callers that
/// want the observation table alongside the combat host.
pub fn observations_of(
    context: &crate::behavior::q3::ai_context::GameAiContext,
) -> &crate::behavior::q3::observations::BotEntityObservations {
    &context.observations
}
