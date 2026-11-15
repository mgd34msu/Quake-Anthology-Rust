// SPDX-License-Identifier: GPL-2.0-or-later
//! Decision network helpers. Port of `bots/behavior/q3/ai-decision.ts`
//! (`botDeathmatch` node dispatch via `run_ai_node` over the
//! `DecisionHost` / `SeekHost` / `ActivateHost` seams).

use super::ai_context::GameAiContext;
use super::ai_state::BotState;

pub const MAX_DECISION_WEIGHTS: usize = 256;
pub const AIR_GOAL: i32 = 128;
pub const CHAT_TEAM: i32 = 1;
pub const CHAT_TELL: i32 = 2;
pub const MOVEMENT_VIEW: i32 = 8 | 1 | 2;

pub fn half_roll(ideal_viewangles: &mut quake_contracts::math::Vec3) {
    ideal_viewangles.z *= 0.5;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotDecisionAction {
    Roam,
    Chase,
    Retreat,
    Fight,
}

impl BotDecisionAction {
    pub fn name(self) -> &'static str {
        match self {
            BotDecisionAction::Roam => "roam",
            BotDecisionAction::Chase => "chase",
            BotDecisionAction::Retreat => "retreat",
            BotDecisionAction::Fight => "fight",
        }
    }
}

pub fn fill_air_goal(
    goal: &mut super::ai_state::BotGoalState,
    surface_end: &quake_contracts::math::Vec3,
    area: i32,
) {
    goal.origin = quake_contracts::math::Vec3 {
        x: surface_end.x,
        y: surface_end.y,
        z: surface_end.z - 2.0,
    };
    goal.area = area;
    goal.mins = quake_contracts::math::Vec3 {
        x: -15.0,
        y: -15.0,
        z: -1.0,
    };
    goal.maxs = quake_contracts::math::Vec3 {
        x: 15.0,
        y: 15.0,
        z: 1.0,
    };
    goal.flags = AIR_GOAL;
    goal.number = 0;
    goal.item_info = 0;
    goal.entity = 0;
}

pub fn decision_score(weights: &[f64], index: usize) -> f64 {
    weights.get(index).copied().unwrap_or(0.0)
}

use crate::behavior::q3::ai_state::AiNode;

pub const BOT_FLAG_FIGHTSUICIDAL: i32 = 64;

/// Host surface for the decision enter/dispatch set
/// (`bots/behavior/q3/ai-decision.ts`); the chat, library, and
/// observer wiring remains staged behind this trait.
pub trait DecisionHost {
    fn client_name(&self, client: i32, max: usize) -> String;
    fn time(&self) -> f64;
    fn random(&self) -> f64;
    fn reset_state(&self, state: &mut super::ai_state::BotState);
    fn top_goal_name(&self, state: &super::ai_state::BotState) -> Option<String>;
    fn reset_move_state(&self, ms: i32);
    fn reset_last_avoid_reach(&self, ms: i32);
    fn reset_goal_state(&self, gs: i32);
    fn reset_avoid_goals(&self, gs: i32);
    fn reset_avoid_reach(&self, ms: i32);
    fn chat_end_level(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_death(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_time(&self, state: &super::ai_state::BotState) -> f64;
    fn enter_chat(&self, cs: i32, destination: i32, to: i32);
    fn enter_move_state(&self, state: &mut super::ai_state::BotState);
}

pub fn bot_record_node_switch(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &super::ai_state::BotState,
    node: &str,
    detail: &str,
    reason: &str,
) {
    // Port of `botRecordNodeSwitch`: gameFormat
    // "%s at %2.1f entered %s: %s from %s\n" with maxBytes 144.
    let name = host.client_name(state.client, 256);
    let time = host.time();
    let line = format!("{name} at {time:>2.1} entered {node}: {detail} from {reason}\n");
    let bytes = line.as_bytes();
    let truncated: &[u8] = if bytes.len() > 144 {
        &bytes[..144]
    } else {
        bytes
    };
    switches.push(String::from_utf8_lossy(truncated).into_owned());
}

// Each enter function sets `state.ai_node` directly after the
// TS mutations; `DecisionHost::enter_move_state` is only the
// activate-stack clear used by `checkLifecycle`.

pub fn ai_enter_stand(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "stand", "", reason);
    state.stand_find_enemy_time = host.time() + 1.0;
    state.ai_node = Some(AiNode::Stand);
}

pub fn ai_enter_seek_activate_entity(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "activate entity", "", reason);
    state.ai_node = Some(AiNode::SeekActivateEntity);
}

pub fn ai_enter_seek_nbg(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    let detail = host
        .top_goal_name(state)
        .map(|name| name.chars().take(143).collect::<String>())
        .unwrap_or_else(|| "no goal".to_string());
    bot_record_node_switch(switches, host, state, "seek NBG", &detail, reason);
    state.ai_node = Some(AiNode::SeekNbg);
}

pub fn ai_enter_seek_ltg(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    let detail = host
        .top_goal_name(state)
        .map(|name| name.chars().take(143).collect::<String>())
        .unwrap_or_else(|| "no goal".to_string());
    bot_record_node_switch(switches, host, state, "seek LTG", &detail, reason);
    state.ai_node = Some(AiNode::SeekLtg);
}

pub fn ai_enter_battle_fight(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "battle fight", "", reason);
    host.reset_last_avoid_reach(state.ms);
    state.ai_node = Some(AiNode::BattleFight);
}

pub fn ai_enter_battle_suicidal_fight(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    ai_enter_battle_fight(switches, host, state, reason);
    state.flags |= BOT_FLAG_FIGHTSUICIDAL;
}

pub fn ai_enter_battle_chase(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "battle chase", "", reason);
    state.chase_time = host.time();
    state.ai_node = Some(AiNode::BattleChase);
}

pub fn ai_enter_battle_retreat(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "battle retreat", "", reason);
    state.ai_node = Some(AiNode::BattleRetreat);
}

pub fn ai_enter_battle_nbg(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "battle NBG", "", reason);
    state.ai_node = Some(AiNode::BattleNbg);
}

pub fn ai_enter_observer(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "observer", "", reason);
    host.reset_state(state);
    state.ai_node = Some(AiNode::Observer);
}

pub fn ai_enter_intermission(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "intermission", "", reason);
    host.reset_state(state);
    if host.chat_end_level(state) {
        host.enter_chat(state.cs, 0, state.chat_to);
    }
    state.ai_node = Some(AiNode::Intermission);
}

pub fn ai_enter_respawn(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    reason: &str,
) {
    bot_record_node_switch(switches, host, state, "respawn", "", reason);
    host.reset_move_state(state.ms);
    host.reset_goal_state(state.gs);
    host.reset_avoid_goals(state.gs);
    host.reset_avoid_reach(state.ms);
    if host.chat_death(state) {
        state.respawn_time = host.time() + host.chat_time(state);
        state.respawn_chat_time = host.time();
    } else {
        state.respawn_time = host.time() + 1.0 + host.random();
        state.respawn_chat_time = 0.0;
    }
    state.respawn_wait = false;
    state.ai_node = Some(AiNode::Respawn);
}

/// `checkLifecycle`: observer/intermission/dead transitions;
/// returns true when a transition happened.
pub fn check_lifecycle(
    switches: &mut Vec<String>,
    host: &impl DecisionHost,
    state: &mut super::ai_state::BotState,
    node: &str,
    is_observer: bool,
    is_intermission: bool,
    is_dead: bool,
    clear_activation: bool,
) -> bool {
    if is_observer {
        if clear_activation {
            host.enter_move_state(state);
        }
        ai_enter_observer(
            switches,
            host,
            state,
            &format!(
                "{}: observer",
                if node == "activate entity" {
                    "active entity"
                } else {
                    node
                }
            ),
        );
        return true;
    }
    if is_intermission {
        if clear_activation {
            host.enter_move_state(state);
        }
        ai_enter_intermission(
            switches,
            host,
            state,
            &format!(
                "{}: {}",
                node,
                if node == "seek nbg" {
                    "intermision"
                } else {
                    "intermission"
                }
            ),
        );
        return true;
    }
    if is_dead {
        if clear_activation {
            host.enter_move_state(state);
        }
        ai_enter_respawn(switches, host, state, &format!("{node}: bot dead"));
        return true;
    }
    false
}

/// Rule-body surface for the node functions; extends the
/// enter set with the per-frame probes (chat, player state,
/// actions). The search/move rules need the combat/navigation
/// hosts and land in later phases.
pub trait DecisionRuleHost: DecisionHost {
    fn is_observer(&self, state: &super::ai_state::BotState) -> bool;
    fn is_intermission(&self, state: &super::ai_state::BotState) -> bool;
    fn is_dead(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_start_level(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_hit_talking(&self, state: &super::ai_state::BotState) -> bool;
    /// `context.library.actions.*` respawn/talk/select-weapon.
    fn actions_respawn(&self, client: i32);
    fn actions_talk(&self, client: i32);
    fn actions_use(&self, client: i32);
}

pub fn ai_node_intermission(
    switches: &mut Vec<String>,
    host: &impl DecisionRuleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if !host.is_intermission(state) {
        if host.chat_start_level(state) {
            state.stand_time = host.time() + bot_chat_time(state);
        } else {
            state.stand_time = host.time() + 2.0;
        }
        ai_enter_stand(switches, host, state, "intermission: chat");
    }
    true
}

pub fn ai_node_observer(
    switches: &mut Vec<String>,
    host: &impl DecisionRuleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if !host.is_observer(state) {
        ai_enter_stand(switches, host, state, "observer: left observer");
    }
    true
}

pub fn bot_chat_time(_state: &super::ai_state::BotState) -> f64 {
    2.0
}

pub fn ai_node_stand<H: DecisionRuleHost + crate::behavior::q3::ai_combat::CombatHost>(
    switches: &mut Vec<String>,
    host: &H,
    state: &mut super::ai_state::BotState,
) -> bool {
    if state.last_frame_health
        > crate::behavior::q3::ai_combat::bot_inventory_value(
            state,
            super::ai_definitions::BotInventory::HEALTH as usize,
        )
        && host.chat_hit_talking(state)
    {
        state.stand_find_enemy_time = (DecisionHost::time(host) + bot_chat_time(state)) + 0.1;
        state.stand_time = (DecisionHost::time(host) + bot_chat_time(state)) + 0.1;
    }
    if state.stand_find_enemy_time < DecisionHost::time(host) {
        if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1) {
            ai_enter_battle_fight(switches, host, state, "stand: found enemy");
            return false;
        }
        state.stand_find_enemy_time = DecisionHost::time(host) + 1.0;
    }
    host.actions_talk(state.client);
    if state.stand_time < DecisionHost::time(host) {
        host.enter_chat(state.cs, 0, state.chat_to);
        ai_enter_seek_ltg(switches, host, state, "stand: time out");
        return false;
    }
    true
}

pub fn ai_node_respawn(
    switches: &mut Vec<String>,
    host: &impl DecisionRuleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if state.respawn_wait {
        if !host.is_dead(state) {
            ai_enter_seek_ltg(switches, host, state, "respawn: respawned");
        } else {
            host.actions_respawn(state.client);
        }
    } else if state.respawn_time < host.time() {
        state.respawn_wait = true;
        host.actions_respawn(state.client);
        if state.respawn_chat_time != 0.0 {
            host.enter_chat(state.cs, 0, state.chat_to);
            state.enemy = -1;
        }
    }
    if state.respawn_chat_time != 0.0 && state.respawn_chat_time < host.time() - 0.5 {
        host.actions_talk(state.client);
    }
    true
}

pub const GOAL_FLAG_ITEM: i32 = 1;
pub const GOAL_FLAG_DROPPED: i32 = 4;
pub const TRAVEL_FLAG_DEFAULT: i32 = 0;
pub const TRAVEL_FLAG_GRAPPLEHOOK: i32 = 1 << 5;
pub const TRAVEL_FLAG_LAVA: i32 = 1 << 3;
pub const TRAVEL_FLAG_SLIME: i32 = 1 << 4;
pub const TRAVEL_FLAG_ROCKETJUMP: i32 = 1 << 6;
pub const BOT_MOVE_RESULT_WAITING: i32 =
    crate::behavior::q3::movement_state::BotMoveResultFlag::Waiting as i32;
pub const BOT_MOVE_RESULT_MOVEMENTWEAPON: i32 =
    crate::behavior::q3::movement_state::BotMoveResultFlag::MovementWeapon as i32;
pub const BOT_MOVE_RESULT_ON_TOP_OF_OBSTACLE: i32 =
    crate::behavior::q3::movement_state::BotMoveResultFlag::OnTopOfObstacle as i32;

/// Host surface for the seek bodies: movement + decision +
/// combat + goals probes. The game runtime implements it.
pub trait SeekHost:
    DecisionRuleHost + super::ai_combat::CombatHost + super::ai_navigation::MovementHost
{
    fn grapple_cvar(&self) -> bool;
    fn in_lava_or_slime(&self, state: &super::ai_state::BotState) -> bool;
    fn can_rocket_jump(&self, state: &super::ai_state::BotState) -> bool;
    fn swimming(&self, state: &super::ai_state::BotState) -> bool;
    fn goals_top(
        &self,
        state: &super::ai_state::BotState,
    ) -> Option<crate::behavior::library::goals::BotGoal>;
    fn goals_second(
        &self,
        state: &super::ai_state::BotState,
    ) -> Option<crate::behavior::library::goals::BotGoal>;
    fn goals_pop(&self, state: &mut super::ai_state::BotState);
    fn goals_empty_stack(&self, state: &mut super::ai_state::BotState);
    fn goals_source_status(
        &self,
        state: &super::ai_state::BotState,
        goal: &crate::behavior::library::goals::BotGoal,
    ) -> i32;
    fn goals_set_avoid_goal_time(
        &self,
        state: &mut super::ai_state::BotState,
        number: i32,
        time: i32,
    );
    fn goals_item_in_vis_but_not_visible(
        &self,
        state: &super::ai_state::BotState,
        goal: &crate::behavior::library::goals::BotGoal,
    ) -> bool;
    fn choose_weapon(&self, state: &mut super::ai_state::BotState);
    fn map_scripts(&self, state: &mut super::ai_state::BotState);
    fn weapon_info_exists(&self, state: &super::ai_state::BotState, weapon: i32) -> bool;
    fn movement_view_target(
        &self,
        state: &super::ai_state::BotState,
        goal: &crate::behavior::library::goals::BotGoal,
    ) -> Option<quake_contracts::math::Vec3>;
    fn predict_obstacles(
        &self,
        state: &mut super::ai_state::BotState,
        goal: &crate::behavior::library::goals::BotGoal,
    ) -> bool;
    fn clear_path(
        &self,
        state: &mut super::ai_state::BotState,
        result: &mut crate::behavior::q3::movement_state::BotMoveResult,
    );
    fn wants_to_retreat(&self, state: &super::ai_state::BotState) -> bool;
    fn high_roll(&self, state: &mut super::ai_state::BotState, target: quake_contracts::math::Vec3);
    fn roam_goal(&self, state: &super::ai_state::BotState) -> quake_contracts::math::Vec3;
}

pub fn look_at(state: &mut super::ai_state::BotState, target: quake_contracts::math::Vec3) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let _ = f;
    state.ideal_viewangles = quake_core::math::vector_to_angles(sub3(target, state.origin));
}

pub fn set_travel_flags(
    host: &impl SeekHost,
    state: &mut super::ai_state::BotState,
    rocket_jump: bool,
) {
    state.tfl = TRAVEL_FLAG_DEFAULT;
    if host.grapple_cvar() {
        state.tfl |= TRAVEL_FLAG_GRAPPLEHOOK;
    }
    if host.in_lava_or_slime(state) {
        state.tfl |= TRAVEL_FLAG_LAVA | TRAVEL_FLAG_SLIME;
    }
    if rocket_jump && host.can_rocket_jump(state) {
        state.tfl |= TRAVEL_FLAG_ROCKETJUMP;
    }
}

pub fn bot_reached_goal(
    host: &impl SeekHost,
    state: &mut super::ai_state::BotState,
    goal: &crate::behavior::library::goals::BotGoal,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let status = host.goals_source_status(state, goal);
    if status != 0 {
        return status == 2;
    }
    if (goal.flags & GOAL_FLAG_ITEM) != 0 {
        if crate::behavior::library::goals::touching_goal(state.origin, goal) {
            if (goal.flags & GOAL_FLAG_DROPPED) == 0 {
                host.goals_set_avoid_goal_time(state, goal.number, -1);
            }
            return true;
        }
        if host.goals_item_in_vis_but_not_visible(state, goal) {
            return true;
        }
        if state.area_num == goal.area
            && state.origin.x > f(goal.origin.x as f64 + goal.mins.x as f64) as f32
            && state.origin.x < f(goal.origin.x as f64 + goal.maxs.x as f64) as f32
            && state.origin.y > f(goal.origin.y as f64 + goal.mins.y as f64) as f32
            && state.origin.y < f(goal.origin.y as f64 + goal.maxs.y as f64) as f32
            && !host.swimming(state)
        {
            return true;
        }
    } else if (goal.flags & AIR_GOAL) != 0 {
        if crate::behavior::library::goals::touching_goal(state.origin, goal)
            || state.last_air_time > f(DecisionHost::time(host) - 1.0)
        {
            return true;
        }
    } else if crate::behavior::library::goals::touching_goal(state.origin, goal) {
        return true;
    }
    false
}

pub fn bot_ai_blocked(
    host: &impl SeekHost,
    state: &mut super::ai_state::BotState,
    result: &crate::behavior::q3::movement_state::BotMoveResult,
) {
    if !result.blocked {
        state.not_blocked_time = DecisionHost::time(host);
        return;
    }
    if result.result_type
        == crate::behavior::q3::movement_state::BotMoveResultType::InSolidArea as i32
    {
        // `botRandomMove`: random sideways step.
        let angle = DecisionHost::random(host) * 360.0;
        let rad = angle * std::f64::consts::PI / 180.0;
        let dir = quake_contracts::math::Vec3 {
            x: rad.cos() as f32,
            y: rad.sin() as f32,
            z: 0.0,
        };
        let _ = host.move_in_direction(
            state.ms,
            dir,
            400.0,
            crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
        );
        return;
    }
    let horizontal = quake_contracts::math::Vec3 {
        x: result.move_direction.x,
        y: result.move_direction.y,
        z: 0.0,
    };
    let mut direction = normalize3(horizontal);
    if length3(horizontal) < 0.1 {
        let angle = DecisionHost::random(host) * 360.0;
        direction = quake_contracts::math::Vec3 {
            x: (angle * std::f64::consts::PI / 180.0).cos() as f32,
            y: (angle * std::f64::consts::PI / 180.0).sin() as f32,
            z: 0.0,
        };
    }
    let mut sideward = cross3(
        direction,
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::AVOIDRIGHT as i32) != 0 {
        sideward = scale3(sideward, -1.0);
    }
    if !host.move_in_direction(
        state.ms,
        sideward,
        400.0,
        crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
    ) {
        state.flags ^= crate::behavior::q3::ai_definitions::BotFlag::AVOIDRIGHT as i32;
        sideward = sub3(sideward, direction);
        let _ = host.move_in_direction(
            state.ms,
            sideward,
            400.0,
            crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
        );
    }
    if state.not_blocked_time < DecisionHost::time(host) - 0.4 {
        match state.ai_node {
            Some(AiNode::SeekNbg) => state.nbg_time = 0.0,
            Some(AiNode::SeekLtg) => state.ltg_time = 0.0,
            _ => {}
        }
    }
}

pub fn ai_node_seek_nbg(
    switches: &mut Vec<String>,
    host: &impl SeekHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if check_lifecycle(
        switches,
        host,
        state,
        "seek nbg",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    set_travel_flags(host, state, true);
    host.map_scripts(state);
    state.enemy = -1;
    let mut goal = crate::behavior::library::goals::BotGoal::blank();
    let top = host.goals_top(state);
    if top.is_none() {
        state.nbg_time = 0.0;
    } else if let Some(top) = top {
        goal = top;
        if bot_reached_goal(host, state, &goal) {
            host.choose_weapon(state);
            state.nbg_time = 0.0;
        }
    }
    if state.nbg_time < DecisionHost::time(host) {
        host.goals_pop(state);
        state.check_time = DecisionHost::time(host) + 0.05;
        ai_enter_seek_ltg(switches, host, state, "seek nbg: time out");
        return false;
    }
    if host.predict_obstacles(state, &goal) {
        return false;
    }
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    host.move_to_goal(&mut result, state.ms, &goal, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.nbg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    host.clear_path(state, &mut result);
    if (result.flags & MOVEMENT_VIEW) != 0 {
        state.ideal_viewangles = result.ideal_view_angles;
    } else if (result.flags & BOT_MOVE_RESULT_WAITING) != 0 {
        if DecisionHost::random(host) < state.think_time * 0.8 {
            look_at(state, host.roam_goal(state));
            seek_half_roll(state);
        }
    } else if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32) == 0
    {
        let next = host.goals_second(state).or_else(|| host.goals_top(state));
        if let Some(next) = next {
            goal = next;
        }
        match host.movement_view_target(state, &goal) {
            Some(target) => look_at(state, target),
            None => {
                state.ideal_viewangles = quake_core::math::vector_to_angles(result.move_direction);
            }
        }
        seek_half_roll(state);
    }
    if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) != 0
        && host.weapon_info_exists(state, result.weapon)
    {
        state.weapon_num = result.weapon;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1) {
        if host.wants_to_retreat(state) {
            ai_enter_battle_nbg(switches, host, state, "seek nbg: found enemy");
        } else {
            DecisionHost::reset_last_avoid_reach(host, state.ms);
            host.goals_empty_stack(state);
            ai_enter_battle_fight(switches, host, state, "seek nbg: found enemy");
        }
    }
    true
}

use quake_core::math::{cross3, length3, normalize3, scale3, sub3};

fn seek_half_roll(state: &mut super::ai_state::BotState) {
    state.ideal_viewangles.z *= 0.5;
}

pub const BOT_MOVE_RESULT_BLOCKEDBYAVOIDSPOT: i32 =
    crate::behavior::q3::movement_state::BotMoveResultFlag::BlockedByAvoidSpot as i32;
pub const MOVEMENT_AIM: i32 = crate::behavior::q3::movement_state::BotMoveResultFlag::MovementView
    as i32
    | crate::behavior::q3::movement_state::BotMoveResultFlag::MovementWeapon as i32;
pub const WEAPON_PLASMAGUN: i32 = 9;
pub const WEAPON_ROCKETLAUNCHER: i32 = 6;
pub const WEAPON_BFG: i32 = 10;

pub trait PathHost: SeekHost {
    fn entity_state(&self, entity: i32) -> Option<(i32, quake_contracts::math::Vec3)>;
    fn activation_weapon(&self, state: &super::ai_state::BotState) -> i32;
    fn cur_weapon(&self, state: &super::ai_state::BotState) -> i32;
    fn actions_attack(&self, client: i32);
    fn mask_shot(&self) -> i32 {
        1 | 0x2000000 | 0x4000000
    }
}

pub fn bot_clear_path(
    host: &impl PathHost,
    state: &mut super::ai_state::BotState,
    result: &mut crate::behavior::q3::movement_state::BotMoveResult,
) {
    use quake_core::math::{length3 as len, vec3 as v3, vector_to_angles};
    if state.kamikaze_body != 0 && (result.flags & MOVEMENT_AIM) == 0 {
        let (number, pos) = host
            .entity_state(state.kamikaze_body)
            .unwrap_or((0, v3(0.0, 0.0, 0.0)));
        let target = v3(pos.x, pos.y, pos.z + 8.0);
        result.ideal_view_angles = vector_to_angles(sub3(target, state.eye));
        result.weapon = host.activation_weapon(state);
        if result.weapon == -1 {
            result.weapon = 0;
        }
        if result.weapon != 0 {
            result.flags |= MOVEMENT_AIM;
            if host.cur_weapon(state) == result.weapon
                && crate::behavior::q3::ai_combat::in_field_of_vision(
                    &state.viewangles,
                    20.0,
                    &result.ideal_view_angles,
                )
            {
                let trace = crate::behavior::q3::ai_combat::CombatHost::trace(
                    host,
                    state.eye,
                    target,
                    state.entity_num,
                    host.mask_shot(),
                );
                if trace.fraction >= 1.0 || trace.entity_num == number {
                    host.actions_attack(state.client);
                }
            }
        }
    }
    if (result.flags & BOT_MOVE_RESULT_BLOCKEDBYAVOIDSPOT) != 0 {
        state.blocked_by_avoid_spot_time = DecisionHost::time(host) + 5.0;
    }
    if state.blocked_by_avoid_spot_time > DecisionHost::time(host)
        && (result.flags & MOVEMENT_AIM) == 0
    {
        let mut best_distance = 300.0f32;
        let mut best_mine = -1i32;
        for index in 0..state.num_prox_mines {
            let entity_num = state.prox_mines[index as usize];
            let (number, pos) = host
                .entity_state(entity_num)
                .unwrap_or((entity_num, v3(0.0, 0.0, 0.0)));
            let _ = number;
            let distance = len(sub3(pos, state.origin));
            if distance < best_distance {
                best_distance = distance;
                best_mine = index;
            }
        }
        if best_mine != -1 {
            let entity_num = state.prox_mines[best_mine as usize];
            let (number, pos) = host
                .entity_state(entity_num)
                .unwrap_or((entity_num, v3(0.0, 0.0, 0.0)));
            let target = v3(pos.x, pos.y, pos.z + 2.0);
            result.ideal_view_angles = vector_to_angles(sub3(target, state.eye));
            use crate::behavior::q3::ai_combat::bot_inventory_value as inv;
            use crate::behavior::q3::ai_definitions::BotInventory as I;
            if inv(state, I::PLASMAGUN as usize) > 0 && inv(state, I::CELLS as usize) > 0 {
                result.weapon = WEAPON_PLASMAGUN;
            } else if inv(state, I::ROCKETLAUNCHER as usize) > 0
                && inv(state, I::ROCKETS as usize) > 0
            {
                result.weapon = WEAPON_ROCKETLAUNCHER;
            } else if inv(state, I::BFG10K as usize) > 0 && inv(state, I::BFGAMMO as usize) > 0 {
                result.weapon = WEAPON_BFG;
            } else {
                result.weapon = 0;
            }
            if result.weapon != 0 {
                result.flags |= MOVEMENT_AIM;
                if host.cur_weapon(state) == result.weapon
                    && crate::behavior::q3::ai_combat::in_field_of_vision(
                        &state.viewangles,
                        20.0,
                        &result.ideal_view_angles,
                    )
                {
                    let trace = crate::behavior::q3::ai_combat::CombatHost::trace(
                        host,
                        state.eye,
                        target,
                        state.entity_num,
                        host.mask_shot(),
                    );
                    if trace.fraction >= 1.0 || trace.entity_num == number {
                        host.actions_attack(state.client);
                    }
                }
            }
        }
    }
}

pub fn remember_enemy_position(
    host: &impl MovementHost,
    state: &mut super::ai_state::BotState,
    origin: quake_contracts::math::Vec3,
    missionpack: bool,
    obelisk_entities: (i32, i32),
) {
    let mut target = origin;
    if state.enemy >= 64
        && missionpack
        && (state.enemy == obelisk_entities.0 || state.enemy == obelisk_entities.1)
    {
        target.z += 16.0;
    }
    let area = bot_point_area_num(host, target);
    if area != 0 {
        state.last_enemy_origin = target;
        state.last_enemy_area_num = area;
    }
}

pub fn objective_nearby_range(
    missionpack: bool,
    gametype: i32,
    carrying: bool,
    harvester_cubes: bool,
    range: f64,
) -> f64 {
    if gametype == crate::behavior::q3::ai_orders::GT_CTF && carrying {
        return 50.0;
    }
    if missionpack {
        if gametype == crate::behavior::q3::ai_orders::GT_1FCTF && carrying {
            return 50.0;
        }
        if gametype == crate::behavior::q3::ai_orders::GT_HARVESTER && harvester_cubes {
            return 80.0;
        }
    }
    range
}

use super::ai_navigation::{bot_point_area_num, MovementHost};

pub trait BattleHost: SeekHost {
    fn debug_build(&self) -> bool;
    fn chat_enemy_suicide(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_kill(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_hit_no_death(&self, state: &super::ai_state::BotState) -> bool;
    fn chat_hit_no_kill(&self, state: &super::ai_state::BotState) -> bool;
    fn battle_use_items(&self, state: &mut super::ai_state::BotState);
    fn aim_at_enemy(&self, state: &mut super::ai_state::BotState);
    fn check_attack(&self, state: &mut super::ai_state::BotState);
    fn enemy_hits(&self, state: &super::ai_state::BotState) -> i32;
    fn wants_to_chase(&self, state: &super::ai_state::BotState) -> bool;
    fn team_goals(&mut self, state: &mut super::ai_state::BotState, retreat: bool);
    fn long_term_goal(
        &mut self,
        state: &mut super::ai_state::BotState,
        flags: i32,
        retreat: bool,
        goal: &mut crate::behavior::library::goals::BotGoal,
    ) -> bool;
    fn nearby_goal(
        &mut self,
        state: &mut super::ai_state::BotState,
        flags: i32,
        goal: &mut crate::behavior::library::goals::BotGoal,
        range: f64,
    ) -> bool;
    fn print_better_enemy(&self);
    fn attack_move(
        &self,
        state: &mut super::ai_state::BotState,
        flags: i32,
    ) -> crate::behavior::q3::movement_state::BotMoveResult;
}

fn retreat_view(
    host: &impl BattleHost,
    state: &mut super::ai_state::BotState,
    goal: &crate::behavior::library::goals::BotGoal,
    result: &crate::behavior::q3::movement_state::BotMoveResult,
) {
    let swim_view = crate::behavior::q3::movement_state::BotMoveResultFlag::SwimView as i32;
    let view_set = crate::behavior::q3::movement_state::BotMoveResultFlag::MovementViewSet as i32;
    if (result.flags
        & (crate::behavior::q3::movement_state::BotMoveResultFlag::MovementView as i32 | swim_view))
        != 0
    {
        state.ideal_viewangles = result.ideal_view_angles;
    } else if (result.flags & view_set) == 0
        && (state.flags & crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32) == 0
    {
        if crate::behavior::q3::ai_navigation::MovementHost::characteristic(
            host,
            state,
            crate::behavior::library::character::Characteristic::AttackSkill,
        ) > 0.3
        {
            host.aim_at_enemy(state);
        } else {
            match host.movement_view_target(state, goal) {
                Some(target) => seek_look_at(state, target),
                None => {
                    state.ideal_viewangles =
                        quake_core::math::vector_to_angles(result.move_direction);
                }
            }
            seek_half_roll(state);
        }
    }
    if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) != 0
        && host.weapon_info_exists(state, result.weapon)
    {
        state.weapon_num = result.weapon;
    }
}

pub fn seek_look_at(state: &mut super::ai_state::BotState, target: quake_contracts::math::Vec3) {
    state.ideal_viewangles = quake_core::math::vector_to_angles(sub3(target, state.origin));
}

pub fn ai_node_battle_fight(
    switches: &mut Vec<String>,
    host: &impl BattleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if check_lifecycle(
        switches,
        host,
        state,
        "battle fight",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, state.enemy)
        && host.debug_build()
    {
        host.print_better_enemy();
    }
    if state.enemy < 0 {
        ai_enter_seek_ltg(switches, host, state, "battle fight: no enemy");
        return false;
    }
    let info = host.entity_info(state.enemy);
    if state.enemy_death_time != 0.0 {
        if state.enemy_death_time < f(DecisionHost::time(host) - 1.0) {
            state.enemy_death_time = 0.0;
            if state.enemy_suicide {
                host.chat_enemy_suicide(state);
            }
            if state.last_killed_player == state.enemy && host.chat_kill(state) {
                state.stand_time = DecisionHost::time(host) + bot_chat_time(state);
                ai_enter_stand(switches, host, state, "battle fight: enemy dead");
            } else {
                state.ltg_time = 0.0;
                ai_enter_seek_ltg(switches, host, state, "battle fight: enemy dead");
            }
            return false;
        }
    } else if host.entity_is_dead(&info) {
        state.enemy_death_time = DecisionHost::time(host);
    }
    if crate::behavior::q3::ai_combat::entity_is_invisible(&info, host.missionpack())
        && !crate::behavior::q3::ai_combat::entity_is_shooting(&info)
        && DecisionHost::random(host) < f(0.2)
    {
        ai_enter_seek_ltg(switches, host, state, "battle fight: invisible");
        return false;
    }
    remember_enemy_position(
        host,
        state,
        info.origin,
        host.missionpack(),
        (host.obelisk_goal(true), host.obelisk_goal(false)),
    );
    crate::behavior::q3::ai_combat::bot_update_battle_inventory(state, info.origin);
    if state.last_frame_health
        > crate::behavior::q3::ai_combat::bot_inventory_value(
            state,
            super::ai_definitions::BotInventory::HEALTH as usize,
        )
        && host.chat_hit_no_death(state)
    {
        state.stand_time = DecisionHost::time(host) + bot_chat_time(state);
        ai_enter_stand(switches, host, state, "battle fight: chat health decreased");
        return false;
    }
    if host.enemy_hits(state) > state.last_hit_count && host.chat_hit_no_kill(state) {
        state.stand_time = DecisionHost::time(host) + bot_chat_time(state);
        ai_enter_stand(switches, host, state, "battle fight: chat hit someone");
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_entity_visible(
        host,
        state.entity_num,
        state.eye,
        state.viewangles,
        360.0,
        state.enemy,
    ) == 0.0
    {
        if host.wants_to_chase(state) {
            ai_enter_battle_chase(switches, host, state, "battle fight: enemy out of sight");
        } else {
            ai_enter_seek_ltg(switches, host, state, "battle fight: enemy out of sight");
        }
        return false;
    }
    host.battle_use_items(state);
    set_travel_flags(host, state, true);
    host.choose_weapon(state);
    let result = host.attack_move(state, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.ltg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    host.aim_at_enemy(state);
    host.check_attack(state);
    if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::FIGHTSUICIDAL as i32) == 0
        && host.wants_to_retreat(state)
    {
        ai_enter_battle_retreat(switches, host, state, "battle fight: wants to retreat");
    }
    true
}

pub fn ai_node_battle_chase(
    switches: &mut Vec<String>,
    host: &mut impl BattleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if check_lifecycle(
        switches,
        host,
        state,
        "battle chase",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    if state.enemy < 0 {
        ai_enter_seek_ltg(switches, host, state, "battle chase: no enemy");
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_entity_visible(
        host,
        state.entity_num,
        state.eye,
        state.viewangles,
        360.0,
        state.enemy,
    ) != 0.0
    {
        ai_enter_battle_fight(switches, host, state, "battle chase");
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1) {
        ai_enter_battle_fight(switches, host, state, "battle chase: better enemy");
        return false;
    }
    if state.last_enemy_area_num == 0 {
        ai_enter_seek_ltg(switches, host, state, "battle chase: no enemy area");
        return false;
    }
    set_travel_flags(host, state, true);
    host.map_scripts(state);
    let mut goal = crate::behavior::library::goals::BotGoal::blank();
    goal.entity = state.enemy;
    goal.area = state.last_enemy_area_num;
    goal.origin = state.last_enemy_origin;
    goal.mins = quake_contracts::math::Vec3 {
        x: -8.0,
        y: -8.0,
        z: -8.0,
    };
    goal.maxs = quake_contracts::math::Vec3 {
        x: 8.0,
        y: 8.0,
        z: 8.0,
    };
    if crate::behavior::library::goals::touching_goal(state.origin, &goal) {
        state.chase_time = 0.0;
    }
    if state.chase_time == 0.0 || state.chase_time < f(DecisionHost::time(host) - 10.0) {
        ai_enter_seek_ltg(switches, host, state, "battle chase: time out");
        return false;
    }
    if state.check_time < DecisionHost::time(host) {
        state.check_time = DecisionHost::time(host) + 1.0;
        if host.nearby_goal(state, state.tfl, &mut goal, 150.0) {
            state.nbg_time = DecisionHost::time(host) + f(f(0.1) * 150.0) + 1.0;
            DecisionHost::reset_last_avoid_reach(host, state.ms);
            ai_enter_battle_nbg(switches, host, state, "battle chase: nbg");
            return false;
        }
    }
    crate::behavior::q3::ai_combat::bot_update_battle_inventory(state, state.last_enemy_origin);
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    host.move_to_goal(&mut result, state.ms, &goal, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.ltg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    if (result.flags & MOVEMENT_VIEW) != 0 {
        state.ideal_viewangles = result.ideal_view_angles;
    } else if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32) == 0
    {
        if state.chase_time > f(DecisionHost::time(host) - 2.0) {
            host.aim_at_enemy(state);
        } else {
            match host.movement_view_target(state, &goal) {
                Some(target) => seek_look_at(state, target),
                None => {
                    state.ideal_viewangles =
                        quake_core::math::vector_to_angles(result.move_direction);
                }
            }
        }
        seek_half_roll(state);
    }
    if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) != 0
        && host.weapon_info_exists(state, result.weapon)
    {
        state.weapon_num = result.weapon;
    }
    if state.area_num == state.last_enemy_area_num {
        state.chase_time = 0.0;
    }
    if host.wants_to_retreat(state) {
        ai_enter_battle_retreat(switches, host, state, "battle chase: wants to retreat");
    }
    true
}

pub fn ai_node_battle_retreat(
    switches: &mut Vec<String>,
    host: &mut impl BattleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if check_lifecycle(
        switches,
        host,
        state,
        "battle retreat",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    if state.enemy < 0 {
        ai_enter_seek_ltg(switches, host, state, "battle retreat: no enemy");
        return false;
    }
    let info = host.entity_info(state.enemy);
    if host.entity_is_dead(&info) {
        ai_enter_seek_ltg(switches, host, state, "battle retreat: enemy dead");
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, state.enemy)
        && host.debug_build()
    {
        host.print_better_enemy();
    }
    set_travel_flags(host, state, false);
    host.map_scripts(state);
    crate::behavior::q3::ai_combat::bot_update_battle_inventory(state, info.origin);
    if host.wants_to_chase(state) {
        host.goals_empty_stack(state);
        ai_enter_battle_chase(switches, host, state, "battle retreat: wants to chase");
        return false;
    }
    if crate::behavior::q3::ai_combat::bot_entity_visible(
        host,
        state.entity_num,
        state.eye,
        state.viewangles,
        360.0,
        state.enemy,
    ) != 0.0
    {
        state.enemy_visible_time = DecisionHost::time(host);
        remember_enemy_position(
            host,
            state,
            info.origin,
            host.missionpack(),
            (host.obelisk_goal(true), host.obelisk_goal(false)),
        );
    }
    if state.enemy_visible_time < f(DecisionHost::time(host) - 4.0) {
        ai_enter_seek_ltg(switches, host, state, "battle retreat: lost enemy");
        return false;
    } else if state.enemy_visible_time < DecisionHost::time(host)
        && crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1)
    {
        ai_enter_battle_fight(switches, host, state, "battle retreat: another enemy");
        return false;
    }
    host.team_goals(state, true);
    host.battle_use_items(state);
    let mut goal = crate::behavior::library::goals::BotGoal::blank();
    if !host.long_term_goal(state, state.tfl, true, &mut goal) {
        ai_enter_battle_suicidal_fight(switches, host, state, "battle retreat: no way out");
        return false;
    }
    if state.check_time < DecisionHost::time(host) {
        state.check_time = DecisionHost::time(host) + 1.0;
        let range = 150.0;
        if host.nearby_goal(
            state,
            state.tfl,
            &mut goal,
            objective_nearby_range(host.missionpack(), host.gametype(), false, false, range),
        ) {
            DecisionHost::reset_last_avoid_reach(host, state.ms);
            state.nbg_time = DecisionHost::time(host) + f(range / 100.0) + 1.0;
            ai_enter_battle_nbg(switches, host, state, "battle retreat: nbg");
            return false;
        }
    }
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    host.move_to_goal(&mut result, state.ms, &goal, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.ltg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    host.choose_weapon(state);
    retreat_view(host, state, &goal, &result);
    host.check_attack(state);
    true
}

pub fn ai_node_battle_nbg(
    switches: &mut Vec<String>,
    host: &impl BattleHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if check_lifecycle(
        switches,
        host,
        state,
        "battle nbg",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    if state.enemy < 0 {
        ai_enter_seek_nbg(switches, host, state, "battle nbg: no enemy");
        return false;
    }
    let info = host.entity_info(state.enemy);
    if host.entity_is_dead(&info) {
        ai_enter_seek_nbg(switches, host, state, "battle nbg: enemy dead");
        return false;
    }
    set_travel_flags(host, state, true);
    host.map_scripts(state);
    if crate::behavior::q3::ai_combat::bot_entity_visible(
        host,
        state.entity_num,
        state.eye,
        state.viewangles,
        360.0,
        state.enemy,
    ) != 0.0
    {
        state.enemy_visible_time = DecisionHost::time(host);
        remember_enemy_position(
            host,
            state,
            info.origin,
            host.missionpack(),
            (host.obelisk_goal(true), host.obelisk_goal(false)),
        );
    }
    let mut goal = crate::behavior::library::goals::BotGoal::blank();
    let top = host.goals_top(state);
    if top.is_none() {
        state.nbg_time = 0.0;
    } else if let Some(top) = top {
        goal = top;
        if bot_reached_goal(host, state, &goal) {
            state.nbg_time = 0.0;
        }
    }
    if state.nbg_time < DecisionHost::time(host) {
        host.goals_pop(state);
        if host.goals_top(state).is_some() {
            ai_enter_battle_retreat(switches, host, state, "battle nbg: time out");
        } else {
            ai_enter_battle_fight(switches, host, state, "battle nbg: time out");
        }
        return false;
    }
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    host.move_to_goal(&mut result, state.ms, &goal, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.nbg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    crate::behavior::q3::ai_combat::bot_update_battle_inventory(state, info.origin);
    host.choose_weapon(state);
    retreat_view(host, state, &goal, &result);
    host.check_attack(state);
    true
}

pub trait ActivateHost: BattleHost + PathHost {
    fn activation_target_visible(
        &self,
        state: &super::ai_state::BotState,
        activation: &super::ai_state::BotActivateGoal,
    ) -> bool;
    fn activation_attack(&self, state: &super::ai_state::BotState);
    fn activation_origin(&self, entity: i32) -> quake_contracts::math::Vec3;
    fn activation_weapon(&self, state: &super::ai_state::BotState) -> i32;
    fn clear_activation_stack(&self, state: &mut super::ai_state::BotState);
    fn print_touched_open(&self);
    fn print_hit_shootable(&self);
}

pub fn ai_node_seek_activate_entity(
    switches: &mut Vec<String>,
    host: &impl ActivateHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if check_lifecycle(
        switches,
        host,
        state,
        "activate entity",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        true,
    ) {
        return false;
    }
    set_travel_flags(host, state, false);
    host.map_scripts(state);
    state.enemy = -1;
    let top = state.activate_stack;
    if top.is_none() {
        host.clear_activation_stack(state);
        ai_enter_seek_nbg(switches, host, state, "activate entity: no goal");
        return false;
    }
    let mut target_visible = false;
    let activation = &state.activate_goal_heap[top.expect("top")];
    let shoot = activation.shoot;
    let goal = activation.goal;
    let goal_entity = goal.entity;
    let target = activation.target;
    let weapon = activation.weapon;
    let origin = activation.origin;
    if shoot {
        let trace = crate::behavior::q3::ai_combat::CombatHost::trace(
            host,
            state.eye,
            target,
            state.entity_num,
            PathHost::mask_shot(host),
        );
        if trace.fraction >= 1.0 || trace.entity_num == goal_entity {
            target_visible = true;
            if PathHost::cur_weapon(host, state) == weapon
                && crate::behavior::q3::ai_combat::in_field_of_vision(
                    &state.viewangles,
                    20.0,
                    &quake_core::math::vector_to_angles(sub3(target, state.eye)),
                )
            {
                host.activation_attack(state);
            }
        }
    }
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    if target_visible {
        let info_origin = host.activation_origin(goal_entity);
        if origin.x != info_origin.x || origin.y != info_origin.y || origin.z != info_origin.z {
            if host.debug_build() {
                host.print_hit_shootable();
            }
            let top = state.activate_stack.expect("top");
            state.activate_goal_heap[top].time = 0.0;
        }
        if state.activate_goal_heap[top.expect("top")].time < DecisionHost::time(host) as f32 {
            crate::behavior::q3::ai_navigation::bot_pop_from_activate_goal_stack(
                &mut state.activate_goal_heap,
                &mut state.activate_stack,
                DecisionHost::time(host) as f32,
            );
            if state.activate_stack.is_some() {
                let next = state.activate_stack.expect("next");
                state.activate_goal_heap[next].time = (DecisionHost::time(host) + 10.0) as f32;
                return false;
            }
            ai_enter_seek_nbg(switches, host, state, "activate entity: time out");
            return false;
        }
    } else {
        if !shoot
            && crate::behavior::library::goals::touching_goal(
                state.origin,
                &crate::behavior::library::goals::BotGoal {
                    origin: goal.origin,
                    area: goal.area,
                    mins: goal.mins,
                    maxs: goal.maxs,
                    entity: goal.entity,
                    number: goal.number,
                    flags: goal.flags,
                    item_info: goal.item_info,
                },
            )
        {
            if host.debug_build() {
                host.print_touched_open();
            }
            let top = state.activate_stack.expect("top");
            state.activate_goal_heap[top].time = 0.0;
        }
        if state.activate_goal_heap[state.activate_stack.expect("top")].time
            < DecisionHost::time(host) as f32
        {
            crate::behavior::q3::ai_navigation::bot_pop_from_activate_goal_stack(
                &mut state.activate_goal_heap,
                &mut state.activate_stack,
                DecisionHost::time(host) as f32,
            );
            if state.activate_stack.is_some() {
                let next = state.activate_stack.expect("next");
                state.activate_goal_heap[next].time = (DecisionHost::time(host) + 10.0) as f32;
                return false;
            }
            ai_enter_seek_nbg(switches, host, state, "activate entity: activated");
            return false;
        }
        if host.predict_obstacles(state, &bot_goal_of(goal)) {
            return false;
        }
        let mut local_goal = bot_goal_of(goal);
        host.move_to_goal(&mut result, state.ms, &local_goal, state.tfl);
        if result.failure {
            DecisionHost::reset_avoid_reach(host, state.ms);
            let top = state.activate_stack.expect("top");
            state.activate_goal_heap[top].time = 0.0;
        }
        bot_ai_blocked(host, state, &result);
        let _ = &mut local_goal;
    }
    host.clear_path(state, &mut result);
    let top = state.activate_stack.expect("activation stack not empty");
    let shoot = state.activate_goal_heap[top].shoot;
    if shoot {
        if (result.flags
            & crate::behavior::q3::movement_state::BotMoveResultFlag::MovementView as i32)
            == 0
        {
            result.ideal_view_angles = quake_core::math::vector_to_angles(sub3(
                state.activate_goal_heap[top].target,
                state.eye,
            ));
            result.flags |=
                crate::behavior::q3::movement_state::BotMoveResultFlag::MovementView as i32;
        }
        if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) == 0 {
            result.flags |= BOT_MOVE_RESULT_MOVEMENTWEAPON;
            state.activate_goal_heap[top].weapon = ActivateHost::activation_weapon(host, state);
            if state.activate_goal_heap[top].weapon == -1 {
                state.activate_goal_heap[top].weapon = 0;
            }
            result.weapon = state.activate_goal_heap[top].weapon;
        }
    }
    if (result.flags & MOVEMENT_VIEW) != 0 {
        state.ideal_viewangles = result.ideal_view_angles;
    } else if (result.flags & BOT_MOVE_RESULT_WAITING) != 0 {
        if DecisionHost::random(host) < f(state.think_time * f(0.8)) {
            seek_look_at(state, host.roam_goal(state));
            seek_half_roll(state);
        }
    } else if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32) == 0
    {
        let mut local_goal = bot_goal_of(state.activate_goal_heap[top].goal);
        match host.movement_view_target(state, &local_goal) {
            Some(target) => seek_look_at(state, target),
            None => {
                state.ideal_viewangles = quake_core::math::vector_to_angles(result.move_direction);
            }
        }
        seek_half_roll(state);
        let _ = &mut local_goal;
    }
    if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) != 0
        && host.weapon_info_exists(state, result.weapon)
    {
        state.weapon_num = result.weapon;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1) {
        if host.wants_to_retreat(state) {
            ai_enter_battle_nbg(switches, host, state, "activate entity: found enemy");
        } else {
            DecisionHost::reset_last_avoid_reach(host, state.ms);
            host.goals_empty_stack(state);
            ai_enter_battle_fight(switches, host, state, "activate entity: found enemy");
        }
        host.clear_activation_stack(state);
    }
    true
}

fn bot_goal_of(goal: super::ai_state::BotGoalState) -> crate::behavior::library::goals::BotGoal {
    crate::behavior::library::goals::BotGoal {
        origin: goal.origin,
        area: goal.area,
        mins: goal.mins,
        maxs: goal.maxs,
        entity: goal.entity,
        number: goal.number,
        flags: goal.flags,
        item_info: goal.item_info,
    }
}

/// Source `runAiNode` dispatch; false runs the next node in
/// the same think. A scripted order re-enters `seek-ltg`
/// first (except on the exempt nodes), exactly like the TS
/// `botOrderActive` pre-check. `None` returns false (the
/// `botDeathmatch` caller enters `seek-ltg` before dispatch,
/// so no node is a caller error here rather than the TS panic).
pub fn run_ai_node(
    switches: &mut Vec<String>,
    host: &mut impl LtgHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    if crate::behavior::orders::bot_order_active(state.scripted_order.as_ref())
        && !matches!(
            state.ai_node,
            Some(AiNode::SeekLtg)
                | Some(AiNode::SeekActivateEntity)
                | Some(AiNode::Respawn)
                | Some(AiNode::Observer)
                | Some(AiNode::Intermission)
        )
    {
        ai_enter_seek_ltg(switches, &*host, state, "scripted order");
    }
    match state.ai_node {
        Some(AiNode::Intermission) => ai_node_intermission(switches, &*host, state),
        Some(AiNode::Observer) => ai_node_observer(switches, &*host, state),
        Some(AiNode::Stand) => ai_node_stand(switches, &*host, state),
        Some(AiNode::SeekActivateEntity) => ai_node_seek_activate_entity(switches, &*host, state),
        Some(AiNode::SeekNbg) => ai_node_seek_nbg(switches, &*host, state),
        Some(AiNode::SeekLtg) => ai_node_seek_ltg(switches, host, state),
        Some(AiNode::BattleFight) => ai_node_battle_fight(switches, &*host, state),
        Some(AiNode::BattleChase) => ai_node_battle_chase(switches, &mut *host, state),
        Some(AiNode::BattleRetreat) => ai_node_battle_retreat(switches, &mut *host, state),
        Some(AiNode::BattleNbg) => ai_node_battle_nbg(switches, &mut *host, state),
        Some(AiNode::Respawn) => ai_node_respawn(switches, &*host, state),
        None => false,
    }
}

/// Long-term-goal host: the seek-ltg body plus the dispatch
/// seams every node needs. `ActivateHost` is a supertrait so
/// `run_ai_node` can dispatch `seek-activate-entity` through
/// the same host (the TS dispatch shares one context).
pub trait LtgHost: BattleHost + ActivateHost {
    fn chat_start(&self, state: &super::ai_state::BotState) -> bool;
    fn wants_to_camp(&self, state: &super::ai_state::BotState) -> bool;
    fn scripted_goal(
        &self,
        state: &super::ai_state::BotState,
    ) -> Option<crate::behavior::library::goals::BotGoal>;
    fn scripted_combat(&self, state: &super::ai_state::BotState) -> bool;
    fn bot_ai_predict_obstacles(
        &self,
        state: &mut super::ai_state::BotState,
        goal: &crate::behavior::library::goals::BotGoal,
    ) -> bool;
}

pub fn ai_node_seek_ltg(
    switches: &mut Vec<String>,
    host: &mut impl LtgHost,
    state: &mut super::ai_state::BotState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if check_lifecycle(
        switches,
        host,
        state,
        "seek ltg",
        host.is_observer(state),
        host.is_intermission(state),
        host.is_dead(state),
        false,
    ) {
        return false;
    }
    BattleHost::team_goals(host, state, false);
    let mut goal = crate::behavior::library::goals::BotGoal::blank();
    let mut have_goal = false;
    if let Some(scripted) = host.scripted_goal(state) {
        goal = scripted;
        have_goal = true;
    } else if host.scripted_combat(state) || host.long_term_goal(state, state.tfl, false, &mut goal)
    {
        have_goal = true;
    }
    if have_goal {
        if host.wants_to_camp(state)
            && state.ltg_type == crate::behavior::q3::ai_definitions::BotLongTermGoal::CAMP as i32
        {
            let _range =
                objective_nearby_range(host.missionpack(), host.gametype(), false, false, 100.0);
        }
        if bot_reached_goal(host, state, &goal) {
            host.choose_weapon(state);
            state.ltg_time = 0.0;
        }
        if state.ltg_type == crate::behavior::q3::ai_definitions::BotLongTermGoal::CAMP as i32 {
            if state.camp_range <= 320.0 && DecisionHost::random(&*host) < state.think_time * f(0.2)
            {
                seek_look_at(state, host.roam_goal(state));
            }
            state.check_time = DecisionHost::time(host) + 1.0;
        }
        if state.ltg_time < DecisionHost::time(host) {
            host.goals_pop(state);
            state.check_time = DecisionHost::time(host) + 0.05;
            ai_enter_seek_nbg(switches, host, state, "seek ltg: time out");
            return false;
        }
    } else {
        state.ltg_time = 0.0;
        if state.check_time < DecisionHost::time(host) {
            state.check_time = DecisionHost::time(host) + 1.0;
            let range =
                objective_nearby_range(host.missionpack(), host.gametype(), false, false, 150.0);
            if host.nearby_goal(state, state.tfl, &mut goal, range) {
                DecisionHost::reset_last_avoid_reach(host, state.ms);
                state.nbg_time = DecisionHost::time(host) + f(range / 100.0) + 1.0;
                ai_enter_battle_nbg(switches, host, state, "seek ltg: nbg");
                return false;
            }
        }
    }
    if host.bot_ai_predict_obstacles(state, &goal) {
        return false;
    }
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    host.move_to_goal(&mut result, state.ms, &goal, state.tfl);
    if result.failure {
        DecisionHost::reset_avoid_reach(host, state.ms);
        state.ltg_time = 0.0;
    }
    bot_ai_blocked(host, state, &result);
    if (result.flags & MOVEMENT_VIEW) != 0 {
        state.ideal_viewangles = result.ideal_view_angles;
    } else if (result.flags & BOT_MOVE_RESULT_WAITING) != 0 {
        if DecisionHost::random(host) < f(state.think_time * f(0.8)) {
            seek_look_at(state, host.roam_goal(state));
            seek_half_roll(state);
        }
    } else if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32) == 0
    {
        match host.movement_view_target(state, &goal) {
            Some(target) => seek_look_at(state, target),
            None => {
                state.ideal_viewangles = quake_core::math::vector_to_angles(result.move_direction);
            }
        }
        seek_half_roll(state);
    }
    if (result.flags & BOT_MOVE_RESULT_MOVEMENTWEAPON) != 0
        && host.weapon_info_exists(state, result.weapon)
    {
        state.weapon_num = result.weapon;
    }
    if crate::behavior::q3::ai_combat::bot_find_enemy(host, state, -1) {
        if host.wants_to_retreat(state) {
            ai_enter_battle_nbg(switches, host, state, "seek ltg: found enemy");
        } else {
            DecisionHost::reset_last_avoid_reach(host, state.ms);
            host.goals_empty_stack(state);
            ai_enter_battle_fight(switches, host, state, "seek ltg: found enemy");
        }
    }
    true
}

#[cfg(test)]
mod tests;

/// `botResetNodeSwitches`: clear the node-switch log.
pub fn bot_reset_node_switches(context: &mut GameAiContext) {
    context.node_switches.clear();
}

/// `botDumpNodeSwitches`: fatal dump of the node-switch log via
/// the engine print route.
pub fn bot_dump_node_switches(context: &GameAiContext, state: &BotState) {
    use quake_core::game_format::{game_format, GameFormatArgument};
    let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 36);
    let header = game_format(
        "%s at %1.1f switched more than %d AI nodes\n",
        &[
            GameFormatArgument::Text(name.clone()),
            GameFormatArgument::Number(context.time),
            GameFormatArgument::Number(
                crate::behavior::q3::ai_definitions::MAX_NODESWITCHES as f64,
            ),
        ],
        144,
    );
    context.library.engine_print(&header);
    for line in &context.node_switches {
        context.library.engine_print(line);
    }
    context.library.engine_print("^1Fatal: ");
}

/// `teamChat`: team-wide initial chat + voice.
///
/// Used by the long-term-goal handlers; extracted here
/// so those staged handlers stay compact.
pub fn team_chat(context: &mut GameAiContext, state: &mut BotState, type_: &str, voice: &str) {
    crate::behavior::q3::ai_chat::bot_initial_chat(context, state, type_, &[]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, 0, CHAT_TEAM, None);
    crate::behavior::q3::ai_voice::bot_voice_chat_only(context, state, -1, voice);
    state.team_message_time = 0.0;
}

/// `acknowledge`: labelled chat ack to the decisionmaker.
pub fn acknowledge(context: &mut GameAiContext, state: &mut BotState, type_: &str, variable: &str) {
    crate::behavior::q3::ai_chat::bot_initial_chat(context, state, type_, &[Some(variable), None]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, state.decisionmaker, CHAT_TELL, None);
    crate::behavior::q3::ai_voice::bot_voice_chat_only(context, state, state.decisionmaker, "yes");
    context.library.actions.action(
        state.client as usize,
        crate::behavior::library::actions::flags::AFFIRMATIVE,
    );
    state.team_message_time = 0.0;
}

/// `selectTeamBase`: red/blue flag or obelisk for the team goal.
pub fn select_team_base(
    context: &GameAiContext,
    state: &BotState,
    goal: &mut super::ai_state::BotGoalState,
    enemy: bool,
    obelisk: bool,
) -> bool {
    use crate::behavior::q3::ai_orders::{bot_team, TEAM_BLUE, TEAM_RED};
    let team = bot_team(context, state);
    if team != TEAM_RED && team != TEAM_BLUE {
        return false;
    }
    let red = (team == TEAM_RED) != enemy;
    let source = if obelisk {
        if red {
            &context.deathmatch.red_obelisk
        } else {
            &context.deathmatch.blue_obelisk
        }
    } else if red {
        &context.deathmatch.ctf_red_flag
    } else {
        &context.deathmatch.ctf_blue_flag
    };
    goal.copy_from(source);
    true
}

/// `wantsCrouch`: random crouch timing from the croucher trait.
pub fn wants_crouch(context: &mut GameAiContext, state: &mut BotState) {
    if state.attack_crouch_time < (context.time - 5.0) as f32 as f64 {
        use crate::behavior::library::character::Characteristic;
        let croucher = context.library.characters.bounded_float(
            state.character as usize,
            Characteristic::Croucher as usize,
            0.0,
            1.0,
        );
        if context.random() < (state.think_time * croucher) as f32 as f64 {
            state.attack_crouch_time = (context.time + 5.0 + croucher * 15.0) as f32 as f64;
        }
    }
}

/// `BotGoal` -> `BotGoalState` (reverse of `bot_goal_of`).
fn goal_state_of(goal: &crate::behavior::library::goals::BotGoal) -> super::ai_state::BotGoalState {
    super::ai_state::BotGoalState {
        origin: goal.origin,
        area: goal.area,
        mins: goal.mins,
        maxs: goal.maxs,
        entity: goal.entity,
        number: goal.number,
        flags: goal.flags,
        item_info: goal.item_info,
    }
}

/// `botGetAirGoal`: an air goal above the bot (traces via the
/// movement host).
pub fn bot_get_air_goal<H: super::ai_navigation::MovementHost>(
    host: &H,
    state: &super::ai_state::BotState,
    goal: &mut super::ai_state::BotGoalState,
) -> bool {
    let bounds = quake_contracts::math::Bounds {
        min: quake_contracts::math::Vec3 {
            x: -15.0,
            y: -15.0,
            z: -2.0,
        },
        max: quake_contracts::math::Vec3 {
            x: 15.0,
            y: 15.0,
            z: 2.0,
        },
    };
    let _ = bounds;
    let above = quake_contracts::math::Vec3 {
        x: state.origin.x,
        y: state.origin.y,
        z: state.origin.z + 1000.0,
    };
    let ceiling = host.trace(state.origin, above, state.entity_num, 1 | 0x10000);
    let surface = host.trace(ceiling.end, state.origin, state.entity_num, 8 | 16 | 32);
    if surface.fraction > 0.0 {
        let area = super::ai_navigation::bot_point_area_num(host, surface.end);
        if area != 0 {
            fill_air_goal(goal, &surface.end, area);
            return true;
        }
    }
    false
}

/// `botGoForAir`: push an air goal or a non-liquid nearby item.
pub fn bot_go_for_air<H: super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    flags: i32,
    long_term_goal: Option<crate::behavior::library::goals::BotGoal>,
    range: f64,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if state.last_air_time < f(context.time - 6.0) {
        let mut goal = super::ai_state::BotGoalState::new();
        if bot_get_air_goal(host, state, &mut goal) {
            let air = bot_goal_of(goal);
            context.library.goals.push_goal(state.gs, air);
            return true;
        }
        let inventory = crate::behavior::library::weights::WeightInventory::List(&state.inventory);
        while context.library.goals.choose_nbg_item(
            state.gs,
            state.origin,
            &inventory,
            flags,
            long_term_goal,
            range,
        ) {
            let Some(nearby) = context.library.goals.get_top_goal(state.gs) else {
                panic!("Selected nearby item has no goal stack entry");
            };
            if (host.point_contents(nearby.origin) & (8 | 16 | 32)) == 0 {
                return true;
            }
            context.library.goals.pop_goal(state.gs);
        }
        context.library.goals.reset_avoid_goals(state.gs);
    }
    false
}

/// `botNearbyGoal`: nearby item, narrowing the range for a
/// flag carrier (the nav travel-time probe is staged).
pub fn bot_nearby_goal<H: super::ai_navigation::MovementHost>(
    host: &H,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    flags: i32,
    long_term_goal: Option<crate::behavior::library::goals::BotGoal>,
    range: f64,
) -> bool {
    if bot_go_for_air(host, context, state, flags, long_term_goal, range) {
        return true;
    }
    let range = if crate::behavior::q3::ai_orders::bot_ctf_carrying_flag_context(context, state)
        != crate::behavior::q3::ai_definitions::BotCtfFlag::NONE
    {
        50.0
    } else {
        range
    };
    let inventory = crate::behavior::library::weights::WeightInventory::List(&state.inventory);
    context.library.goals.choose_nbg_item(
        state.gs,
        state.origin,
        &inventory,
        flags,
        long_term_goal,
        range,
    )
}

/// `botGetItemLongTermGoal`: pop/reach handling + re-choose.
pub fn bot_get_item_long_term_goal<H: SeekHost>(
    host: &H,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    flags: i32,
    goal: &mut super::ai_state::BotGoalState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    match context.library.goals.get_top_goal(state.gs) {
        None => state.ltg_time = 0.0,
        Some(top) => {
            goal.copy_from(&goal_state_of(&top));
            if bot_reached_goal(host, state, &top) {
                host.choose_weapon(state);
                state.ltg_time = 0.0;
            }
        }
    }
    if state.ltg_time < context.time {
        context.library.goals.pop_goal(state.gs);
        let inventory = crate::behavior::library::weights::WeightInventory::List(&state.inventory);
        if context
            .library
            .goals
            .choose_ltg_item(state.gs, state.origin, &inventory, flags)
        {
            state.ltg_time = f(context.time + 20.0);
        } else {
            if context.library.debug_build() {
                let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 128);
                context
                    .library
                    .engine_print(&format!("{name}: no valid ltg (probably stuck)\n"));
            }
            context.library.goals.reset_avoid_goals(state.gs);
            context.library.move_states.reset_avoid_reach(state.ms);
        }
        match context.library.goals.get_top_goal(state.gs) {
            None => return false,
            Some(next) => goal.copy_from(&goal_state_of(&next)),
        }
    }
    true
}

/// `updateCompanionGoal`: aim a team goal at a companion.
fn update_companion_goal<H: SeekHost>(
    host: &H,
    goal: &mut super::ai_state::BotGoalState,
    companion: i32,
    origin: quake_contracts::math::Vec3,
) {
    let area = super::ai_navigation::bot_point_area_num(host, origin);
    if area != 0 && host.area_reachability(area) != 0 {
        goal.entity = companion;
        goal.area = area;
        goal.origin = origin;
        goal.mins = quake_contracts::math::Vec3 {
            x: -8.0,
            y: -8.0,
            z: -8.0,
        };
        goal.maxs = quake_contracts::math::Vec3 {
            x: 8.0,
            y: 8.0,
            z: 8.0,
        };
    }
}

/// `botAlternateRoute`: prefer the alt-route goal while armed.
fn bot_alternate_route(
    host: &impl SeekHost,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    goal: &mut super::ai_state::BotGoalState,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if state.alt_route_goal.area != 0 {
        if state.reached_alt_route_goal_time == 0.0 {
            let alt = state.alt_route_goal.clone();
            let time = host.travel_time(state, alt.area, state.tfl);
            if time != 0 && time < 20 {
                state.reached_alt_route_goal_time = context.time;
            }
        }
        let alt = state.alt_route_goal.clone();
        goal.copy_from(&alt);
    }
}

/// `botGetLongTermGoal`: the long-term goal dispatch (team,
/// defend, KILL, GETITEM, CAMP, PATROL, CTF/one-flag/obelisk/
/// harvester goals).
pub fn bot_get_long_term_goal<H: SeekHost>(
    host: &H,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    flags: i32,
    retreat: bool,
    goal: &mut super::ai_state::BotGoalState,
) -> bool {
    use crate::behavior::q3::ai_definitions::{
        BotCtfFlag, BotLongTermGoal, BotPatrolFlag, CTF_RETURNFLAG_TIME,
    };
    use crate::behavior::q3::ai_orders::{
        bot_ctf_carrying_flag_context, bot_harvester_carrying_cubes_context, GT_CTF,
    };
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let missionpack = state.product == "missionpack";
    let gametype = context.game_type();
    let team_player = |context: &super::ai_context::GameAiContext,
                       state: &super::ai_state::BotState| {
        crate::behavior::q3::ai_orders::bot_team(context, state)
    };

    if state.ltg_type == BotLongTermGoal::TEAMHELP as i32 && !retreat {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 36);
            acknowledge(context, state, "help_start", &name);
        }
        if state.team_goal_time < context.time {
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        if state.teammate_visible_time < f(context.time - 10.0) {
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        let info = crate::behavior::q3::ai_combat::bot_entity_info(context, state.teammate);
        if crate::behavior::q3::ai_combat::bot_entity_visible(
            host,
            state.entity_num,
            state.eye,
            state.viewangles,
            360.0,
            state.teammate,
        ) != 0.0
        {
            let direction = quake_core::math::sub3(info.origin, state.origin);
            if (quake_core::math::dot3(direction, direction) as f64) < 100.0 * 100.0 {
                context.library.move_states.reset_avoid_reach(state.ms);
                return false;
            }
        } else {
            state.teammate_visible_time = context.time;
        }
        if info.valid {
            update_companion_goal(host, &mut state.team_goal, state.teammate, info.origin);
        }
        goal.copy_from(&state.team_goal);
        return true;
    }
    if state.ltg_type == BotLongTermGoal::TEAMACCOMPANY as i32 && !retreat {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 36);
            acknowledge(context, state, "accompany_start", &name);
        }
        if state.team_goal_time < context.time {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 36);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "accompany_stop",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        let info = crate::behavior::q3::ai_combat::bot_entity_info(context, state.teammate);
        if crate::behavior::q3::ai_combat::bot_entity_visible(
            host,
            state.entity_num,
            state.eye,
            state.viewangles,
            360.0,
            state.teammate,
        ) != 0.0
        {
            state.teammate_visible_time = context.time;
            let direction = quake_core::math::sub3(info.origin, state.origin);
            let formation_sq = state.formation_dist * state.formation_dist;
            if (quake_core::math::dot3(direction, direction) as f64) < f(formation_sq) {
                let self_info =
                    crate::behavior::q3::ai_combat::bot_entity_info(context, state.entity_num);
                if f(self_info.origin.z as f64 + self_info.maxs.z as f64)
                    > f(info.origin.z as f64 + info.mins.z as f64)
                    && f(self_info.origin.x as f64 + self_info.maxs.x as f64)
                        > f(info.origin.x as f64 + info.mins.x as f64 - 4.0)
                    && f(self_info.origin.x as f64 + self_info.mins.x as f64)
                        < f(info.origin.x as f64 + info.maxs.x as f64 + 4.0)
                    && f(self_info.origin.y as f64 + self_info.maxs.y as f64)
                        > f(info.origin.y as f64 + info.mins.y as f64 - 4.0)
                    && f(self_info.origin.y as f64 + self_info.mins.y as f64)
                        < f(info.origin.y as f64 + info.maxs.y as f64 + 4.0)
                    && f(self_info.origin.z as f64 + self_info.maxs.z as f64)
                        > f(info.origin.z as f64 + info.mins.z as f64 - 4.0)
                    && f(self_info.origin.z as f64 + self_info.mins.z as f64)
                        < f(info.origin.z as f64 + info.maxs.z as f64 + 4.0)
                {
                    let forward = super::ai_navigation::qvm_angle_vectors_forward(&info.angles);
                    let horizontal = quake_core::math::normalize3(quake_contracts::math::Vec3 {
                        x: forward.x,
                        y: forward.y,
                        z: 0.0,
                    });
                    let away = quake_core::math::normalize3(quake_core::math::sub3(
                        state.origin,
                        info.origin,
                    ));
                    if quake_core::math::dot3(horizontal, away) as f64 > f(0.7) {
                        host.move_in_direction(state.ms, away, 400.0, 0);
                    }
                }
                wants_crouch(context, state);
                if host.swimming(state) {
                    state.attack_crouch_time = f(context.time - 1.0);
                }
                if state.arrive_time < f(context.time - 2.0) {
                    if state.arrive_time == 0.0 {
                        context.library.actions.gesture(state.client as usize);
                        let name = crate::behavior::q3::ai_orders::easy_client_name(
                            context,
                            state.teammate,
                            36,
                        );
                        crate::behavior::q3::ai_chat::bot_initial_chat(
                            context,
                            state,
                            "accompany_arrive",
                            &[Some(&name)],
                        );
                        context.library.chat.enter_chat(
                            state.cs as usize,
                            state.teammate,
                            CHAT_TELL,
                            None,
                        );
                        state.arrive_time = context.time;
                    } else if state.attack_crouch_time > context.time {
                        context.library.actions.crouch(state.client as usize);
                    } else if context.random() < f(state.think_time * f(0.05)) {
                        context.library.actions.gesture(state.client as usize);
                    }
                }
                if state.arrive_time > f(context.time - 2.0) {
                    look_at(state, info.origin);
                    half_roll(&mut state.ideal_viewangles);
                } else if context.random() < f(state.think_time * f(0.8)) {
                    let roam = super::ai_navigation::bot_roam_goal(host, state);
                    look_at(state, roam);
                    half_roll(&mut state.ideal_viewangles);
                }
                if bot_go_for_air(
                    host,
                    context,
                    state,
                    state.tfl,
                    Some(bot_goal_of(state.team_goal.clone())),
                    400.0,
                ) {
                    context.library.move_states.reset_last_avoid_reach(state.ms);
                    state.nbg_time = f(context.time + 8.0);
                    ai_enter_seek_nbg(
                        &mut context.node_switches,
                        host,
                        state,
                        "BotLongTermGoal: go for air",
                    );
                    return false;
                }
                context.library.move_states.reset_avoid_reach(state.ms);
                return false;
            }
        }
        if info.valid {
            update_companion_goal(host, &mut state.team_goal, state.teammate, info.origin);
        }
        goal.copy_from(&state.team_goal);
        if state.teammate_visible_time < f(context.time - 60.0) {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 36);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "accompany_cannotfind",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
            state.ltg_type = BotLongTermGoal::NONE as i32;
            state.teammate_visible_time = context.time;
        }
        return true;
    }
    if state.ltg_type == BotLongTermGoal::DEFENDKEYAREA as i32 {
        let away = host.travel_time(state, state.team_goal.area, 0);
        if (away as f64) > state.defend_away_range {
            state.defend_away_time = 0.0;
        }
    }
    if state.ltg_type == BotLongTermGoal::DEFENDKEYAREA as i32
        && !retreat
        && state.defend_away_time < context.time
    {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let name = context.library.goals.goal_name(state.team_goal.number);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "defend_start",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, 0, CHAT_TEAM, None);
            crate::behavior::q3::ai_team::bot_voice_chat_only(context, state, -1, "ondefense");
            state.team_message_time = 0.0;
        }
        goal.copy_from(&state.team_goal);
        if state.team_goal_time < context.time {
            let name = context.library.goals.goal_name(state.team_goal.number);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "defend_stop",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, 0, CHAT_TEAM, None);
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        let direction = quake_core::math::sub3(goal.origin, state.origin);
        if (quake_core::math::dot3(direction, direction) as f64) < 70.0 * 70.0 {
            context.library.move_states.reset_avoid_reach(state.ms);
            state.defend_away_time = f(f(context.time + 3.0) + f(3.0 * context.random()));
            let persistent = crate::behavior::q3::ai_combat::PERSISTANT_WEAPONS
                .iter()
                .any(|(index, _, _)| state.inventory_value(*index as usize) != 0);
            state.defend_away_range =
                if crate::behavior::q3::ai_combat::bot_has_persistant_powerup_and_weapon(
                    missionpack,
                    persistent,
                    state.inventory_value(
                        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
                    ),
                    state.inventory_value(
                        crate::behavior::q3::ai_definitions::BotInventory::ARMOR as usize,
                    ),
                    &crate::behavior::q3::ai_combat::PERSISTANT_WEAPONS,
                ) {
                    100.0
                } else {
                    350.0
                };
        }
        return true;
    }
    if state.ltg_type == BotLongTermGoal::KILL as i32 && !retreat {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let name = crate::behavior::q3::ai_orders::easy_client_name(
                context,
                state.team_goal.entity,
                36,
            );
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "kill_start",
                &[Some(&name)],
            );
            context.library.chat.enter_chat(
                state.cs as usize,
                state.decisionmaker,
                CHAT_TELL,
                None,
            );
            state.team_message_time = 0.0;
        }
        if state.last_killed_player == state.team_goal.entity {
            let name = crate::behavior::q3::ai_orders::easy_client_name(
                context,
                state.team_goal.entity,
                36,
            );
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "kill_done",
                &[Some(&name)],
            );
            context.library.chat.enter_chat(
                state.cs as usize,
                state.decisionmaker,
                CHAT_TELL,
                None,
            );
            state.last_killed_player = -1;
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        if state.team_goal_time < context.time {
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        return bot_get_item_long_term_goal(host, context, state, flags, goal);
    }
    if state.ltg_type == BotLongTermGoal::GETITEM as i32 && !retreat {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let name = context.library.goals.goal_name(state.team_goal.number);
            acknowledge(context, state, "getitem_start", &name);
        }
        goal.copy_from(&state.team_goal);
        if state.team_goal_time < context.time {
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        let lib_goal = bot_goal_of(*goal);
        let status = context
            .library
            .goals
            .source_goal_status(state.client, lib_goal);
        if status == crate::behavior::library::goals::SourceGoalStatus::Unavailable {
            state.ltg_type = BotLongTermGoal::NONE as i32;
            return false;
        }
        if status == crate::behavior::library::goals::SourceGoalStatus::Available {
            return true;
        }
        if context.library.goals.item_goal_in_vis_but_not_visible(
            state.entity_num,
            state.eye,
            state.viewangles,
            lib_goal,
        ) {
            let name = context.library.goals.goal_name(state.team_goal.number);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "getitem_notthere",
                &[Some(&name)],
            );
            context.library.chat.enter_chat(
                state.cs as usize,
                state.decisionmaker,
                CHAT_TELL,
                None,
            );
            state.ltg_type = BotLongTermGoal::NONE as i32;
        } else if bot_reached_goal(host, state, &bot_goal_of(*goal)) {
            let name = context.library.goals.goal_name(state.team_goal.number);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "getitem_gotit",
                &[Some(&name)],
            );
            context.library.chat.enter_chat(
                state.cs as usize,
                state.decisionmaker,
                CHAT_TELL,
                None,
            );
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        return true;
    }
    if (state.ltg_type == BotLongTermGoal::CAMP as i32
        || state.ltg_type == BotLongTermGoal::CAMPORDER as i32)
        && !retreat
    {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            if state.ltg_type == BotLongTermGoal::CAMPORDER as i32 {
                let name =
                    crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 36);
                acknowledge(context, state, "camp_start", &name);
            }
            state.team_message_time = 0.0;
        }
        goal.copy_from(&state.team_goal);
        if state.team_goal_time < context.time {
            if state.ltg_type == BotLongTermGoal::CAMPORDER as i32 {
                crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "camp_stop", &[]);
                context.library.chat.enter_chat(
                    state.cs as usize,
                    state.decisionmaker,
                    CHAT_TELL,
                    None,
                );
            }
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        let direction = quake_core::math::sub3(goal.origin, state.origin);
        if (quake_core::math::dot3(direction, direction) as f64) < 60.0 * 60.0 {
            if state.arrive_time == 0.0 {
                if state.ltg_type == BotLongTermGoal::CAMPORDER as i32 {
                    let name = crate::behavior::q3::ai_orders::easy_client_name(
                        context,
                        state.teammate,
                        36,
                    );
                    crate::behavior::q3::ai_chat::bot_initial_chat(
                        context,
                        state,
                        "camp_arrive",
                        &[Some(&name)],
                    );
                    context.library.chat.enter_chat(
                        state.cs as usize,
                        state.decisionmaker,
                        CHAT_TELL,
                        None,
                    );
                    crate::behavior::q3::ai_team::bot_voice_chat_only(
                        context,
                        state,
                        state.decisionmaker,
                        "inposition",
                    );
                }
                state.arrive_time = context.time;
            }
            if context.random() < f(state.think_time * f(0.8)) {
                let roam = super::ai_navigation::bot_roam_goal(host, state);
                look_at(state, roam);
                half_roll(&mut state.ideal_viewangles);
            }
            wants_crouch(context, state);
            if state.attack_crouch_time > context.time {
                context.library.actions.crouch(state.client as usize);
            }
            if host.swimming(state) {
                state.attack_crouch_time = f(context.time - 1.0);
            }
            if (super::ai_navigation::MovementHost::point_contents(host, state.eye) & (8 | 16 | 32))
                != 0
            {
                if state.ltg_type == BotLongTermGoal::CAMPORDER as i32 {
                    crate::behavior::q3::ai_chat::bot_initial_chat(
                        context,
                        state,
                        "camp_stop",
                        &[],
                    );
                    context.library.chat.enter_chat(
                        state.cs as usize,
                        state.decisionmaker,
                        CHAT_TELL,
                        None,
                    );
                    if state.last_goal_ltg_type == BotLongTermGoal::CAMPORDER as i32 {
                        state.last_goal_ltg_type = BotLongTermGoal::NONE as i32;
                    }
                }
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            context.library.move_states.reset_avoid_reach(state.ms);
            return false;
        }
        return true;
    }
    if state.ltg_type == BotLongTermGoal::PATROL as i32 && !retreat {
        if state.team_message_time != 0.0 && state.team_message_time < context.time {
            let mut route = String::new();
            let mut point = state.patrol_points;
            while let Some(index) = point {
                let name = context.deathmatch.waypoints[index].name.clone();
                let next = context.deathmatch.waypoints[index].next;
                route.push_str(&name);
                if next.is_some() {
                    route.push_str(" to ");
                }
                point = next;
            }
            acknowledge(context, state, "patrol_start", &route);
        }
        if state.current_patrol_point.is_none() {
            state.ltg_type = BotLongTermGoal::NONE as i32;
            return false;
        }
        let current = state.current_patrol_point.unwrap();
        let current_goal = context.deathmatch.waypoints[current].goal.clone();
        if crate::behavior::library::goals::touching_goal(
            state.origin,
            &bot_goal_of(current_goal.clone()),
        ) {
            if (state.patrol_flags & BotPatrolFlag::BACK as i32) != 0 {
                let prev = context.deathmatch.waypoints[current].prev;
                if let Some(prev) = prev {
                    state.current_patrol_point = Some(prev);
                } else {
                    state.current_patrol_point = context.deathmatch.waypoints[current].next;
                    state.patrol_flags &= !(BotPatrolFlag::BACK as i32);
                }
            } else if context.deathmatch.waypoints[current].next.is_some() {
                let next = context.deathmatch.waypoints[current].next.unwrap();
                state.current_patrol_point = Some(next);
            } else {
                let prev = context.deathmatch.waypoints[current].prev;
                state.current_patrol_point = prev;
                if prev.is_some() {
                    state.patrol_flags |= BotPatrolFlag::BACK as i32;
                }
            }
        }
        if state.team_goal_time < context.time {
            crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "patrol_stop", &[]);
            context.library.chat.enter_chat(
                state.cs as usize,
                state.decisionmaker,
                CHAT_TELL,
                None,
            );
            state.ltg_type = BotLongTermGoal::NONE as i32;
        }
        if state.current_patrol_point.is_none() {
            state.ltg_type = BotLongTermGoal::NONE as i32;
            return false;
        }
        let current_goal = context.deathmatch.waypoints[state.current_patrol_point.unwrap()]
            .goal
            .clone();
        goal.copy_from(&current_goal);
        return true;
    }
    if gametype == GT_CTF {
        if state.ltg_type == BotLongTermGoal::GETFLAG as i32 {
            if state.team_message_time != 0.0 && state.team_message_time < context.time {
                team_chat(context, state, "captureflag_start", "ongetflag");
            }
            if !select_team_base(context, state, goal, true, false) {
                state.ltg_type = BotLongTermGoal::NONE as i32;
                return false;
            }
            if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal)) {
                let team = team_player(context, state);
                if team == crate::behavior::q3::ai_orders::TEAM_RED {
                    state.blue_flag_status = 1;
                } else if team == crate::behavior::q3::ai_orders::TEAM_BLUE {
                    state.red_flag_status = 1;
                }
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            if state.team_goal_time < context.time {
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            bot_alternate_route(host, context, state, goal);
            return true;
        }
        if state.ltg_type == BotLongTermGoal::RUSHBASE as i32
            && state.rush_base_away_time < context.time
        {
            if !select_team_base(context, state, goal, false, false) {
                state.ltg_type = BotLongTermGoal::NONE as i32;
                return false;
            }
            if bot_ctf_carrying_flag_context(context, state) == BotCtfFlag::NONE {
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            if state.team_goal_time < context.time {
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal)) {
                if bot_ctf_carrying_flag_context(context, state) != BotCtfFlag::NONE {
                    context.library.move_states.reset_avoid_reach(state.ms);
                    state.rush_base_away_time =
                        f(f(context.time + 5.0) + f(10.0 * context.random()));
                } else {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
            }
            bot_alternate_route(host, context, state, goal);
            return true;
        }
        if state.ltg_type == BotLongTermGoal::RETURNFLAG as i32 {
            if state.team_message_time != 0.0 && state.team_message_time < context.time {
                team_chat(context, state, "returnflag_start", "onreturnflag");
            }
            if !select_team_base(context, state, goal, true, false) {
                state.ltg_type = BotLongTermGoal::NONE as i32;
                return false;
            }
            if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal)) {
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            if state.team_goal_time < context.time {
                state.ltg_type = BotLongTermGoal::NONE as i32;
            }
            bot_alternate_route(host, context, state, goal);
            return true;
        }
    } else if missionpack {
        if gametype == crate::behavior::q3::ai_orders::GT_1FCTF {
            if state.ltg_type == BotLongTermGoal::GETFLAG as i32 {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "captureflag_start", "ongetflag");
                }
                goal.copy_from(&context.deathmatch.ctf_neutral_flag);
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                return true;
            }
            if state.ltg_type == BotLongTermGoal::RUSHBASE as i32 {
                if !select_team_base(context, state, goal, true, false) {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                    return false;
                }
                if !crate::behavior::q3::ai_orders::bot_1fctf_carrying_flag_context(context, state)
                {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                bot_alternate_route(host, context, state, goal);
                return true;
            }
            if state.ltg_type == BotLongTermGoal::ATTACKENEMYBASE as i32
                && state.attack_away_time < context.time
            {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "attackenemybase_start", "onoffense");
                }
                if !select_team_base(context, state, goal, true, false) {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                    return false;
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.attack_away_time = f(f(context.time + 2.0) + f(5.0 * context.random()));
                }
                return true;
            }
            if state.ltg_type == BotLongTermGoal::RETURNFLAG as i32 {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "returnflag_start", "onreturnflag");
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                return bot_get_item_long_term_goal(host, context, state, flags, goal);
            }
        } else if gametype == crate::behavior::q3::ai_orders::GT_OBELISK {
            if state.ltg_type == BotLongTermGoal::ATTACKENEMYBASE as i32
                && state.attack_away_time < context.time
            {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "attackenemybase_start", "onoffense");
                }
                if !select_team_base(context, state, goal, true, true) {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                    return false;
                }
                // Feeling-bad weakness comes from knowledge tactics
                // (world host); melee/health rules are local.
                let scared = crate::behavior::q3::ai_combat::bot_feeling_bad(
                    host.weapon_melee(state),
                    state.inventory_value(
                        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
                    ),
                    0,
                );
                if scared > 50 {
                    return bot_get_item_long_term_goal(host, context, state, flags, goal);
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.attack_away_time = f(f(context.time + 3.0) + f(5.0 * context.random()));
                }
                let direction = quake_core::math::sub3(state.origin, goal.origin);
                if (quake_core::math::dot3(direction, direction) as f64) < 60.0 * 60.0 {
                    state.attack_away_time = f(f(context.time + 3.0) + f(5.0 * context.random()));
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                bot_alternate_route(host, context, state, goal);
                return true;
            }
        } else if gametype == crate::behavior::q3::ai_orders::GT_HARVESTER {
            if state.ltg_type == BotLongTermGoal::RUSHBASE as i32 {
                if !select_team_base(context, state, goal, true, true) {
                    crate::behavior::q3::ai_orders::bot_go_harvest(host, context, state);
                    return false;
                }
                if !bot_harvester_carrying_cubes_context(context, state) {
                    crate::behavior::q3::ai_orders::bot_go_harvest(host, context, state);
                    return false;
                }
                if state.team_goal_time < context.time {
                    crate::behavior::q3::ai_orders::bot_go_harvest(host, context, state);
                    return false;
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    crate::behavior::q3::ai_orders::bot_go_harvest(host, context, state);
                    return false;
                }
                bot_alternate_route(host, context, state, goal);
                return true;
            }
            if state.ltg_type == BotLongTermGoal::ATTACKENEMYBASE as i32
                && state.attack_away_time < context.time
            {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "attackenemybase_start", "onoffense");
                }
                if !select_team_base(context, state, goal, true, true) {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                    return false;
                }
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.attack_away_time = f(f(context.time + 2.0) + f(5.0 * context.random()));
                }
                return true;
            }
            if state.ltg_type == BotLongTermGoal::HARVEST as i32
                && state.harvest_away_time < context.time
            {
                if state.team_message_time != 0.0 && state.team_message_time < context.time {
                    team_chat(context, state, "harvest_start", "onoffense");
                }
                goal.copy_from(&context.deathmatch.neutral_obelisk);
                if state.team_goal_time < context.time {
                    state.ltg_type = BotLongTermGoal::NONE as i32;
                }
                if crate::behavior::library::goals::touching_goal(state.origin, &bot_goal_of(*goal))
                {
                    state.harvest_away_time = f(f(context.time + 4.0) + f(3.0 * context.random()));
                }
                return true;
            }
        }
    }
    bot_get_item_long_term_goal(host, context, state, flags, goal)
}

/// `botLongTermGoal`: lead-follow wrapper over GetLongTermGoal.
pub fn bot_long_term_goal<H: SeekHost>(
    host: &H,
    context: &mut super::ai_context::GameAiContext,
    state: &mut super::ai_state::BotState,
    flags: i32,
    retreat: bool,
    goal: &mut super::ai_state::BotGoalState,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if state.lead_time > 0.0 && !retreat {
        if state.lead_time < context.time {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.lead_teammate, 36);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "lead_stop",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
            state.lead_time = 0.0;
            return bot_get_long_term_goal(host, context, state, flags, retreat, goal);
        }
        if state.lead_message_time < 0.0 && (-state.lead_message_time) < context.time {
            let name =
                crate::behavior::q3::ai_orders::easy_client_name(context, state.lead_teammate, 36);
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "followme",
                &[Some(&name)],
            );
            context
                .library
                .chat
                .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
            state.lead_message_time = context.time;
        }
        let info = crate::behavior::q3::ai_combat::bot_entity_info(context, state.lead_teammate);
        if info.valid {
            update_companion_goal(
                host,
                &mut state.lead_team_goal,
                state.lead_teammate,
                info.origin,
            );
        }
        if crate::behavior::q3::ai_combat::bot_entity_visible(
            host,
            state.entity_num,
            state.eye,
            state.viewangles,
            360.0,
            state.lead_teammate,
        ) != 0.0
        {
            state.lead_visible_time = context.time;
        }
        if state.lead_visible_time < f(context.time - 1.0) {
            state.lead_backup_time = f(context.time + 2.0);
        }
        let direction = quake_core::math::sub3(state.origin, state.lead_team_goal.origin);
        let distance_squared = quake_core::math::dot3(direction, direction) as f64;
        if state.lead_backup_time > context.time {
            if state.lead_message_time < f(context.time - 20.0) {
                let name = crate::behavior::q3::ai_orders::easy_client_name(
                    context,
                    state.lead_teammate,
                    36,
                );
                crate::behavior::q3::ai_chat::bot_initial_chat(
                    context,
                    state,
                    "followme",
                    &[Some(&name)],
                );
                context
                    .library
                    .chat
                    .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
                state.lead_message_time = context.time;
            }
            if distance_squared < 100.0 * 100.0 {
                state.lead_backup_time = 0.0;
            }
            goal.copy_from(&state.lead_team_goal);
            return true;
        } else if distance_squared > 500.0 * 500.0 {
            if state.lead_message_time < f(context.time - 20.0) {
                let name = crate::behavior::q3::ai_orders::easy_client_name(
                    context,
                    state.lead_teammate,
                    36,
                );
                crate::behavior::q3::ai_chat::bot_initial_chat(
                    context,
                    state,
                    "followme",
                    &[Some(&name)],
                );
                context
                    .library
                    .chat
                    .enter_chat(state.cs as usize, state.teammate, CHAT_TELL, None);
                state.lead_message_time = context.time;
            }
            look_at(state, info.origin);
            half_roll(&mut state.ideal_viewangles);
            return false;
        }
    }
    bot_get_long_term_goal(host, context, state, flags, retreat, goal)
}
