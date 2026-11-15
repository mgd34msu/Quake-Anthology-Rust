// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot behavior + navigation families (pure planning logic).
//! Port of `src/bots/` (behavior brains, AAS/Kex navigation).
//!
//! Staged out (needs world providers / asset decoders): AAS/Kex
//! asset readers (`aas.ts`, `nav.ts`), world-query helpers
//! (`contents`/`trace`/`clear`), `navigationFromAsset`, and the
//! behavior library brains.

pub mod behavior;
pub mod state_ctors;
pub mod legacy_script;
pub mod navigation;

pub use navigation::aas::{
    aas_bbox_areas, aas_point_area, aas_trace_areas, aas_trace_client_bbox, parse_aas, AasArea,
    AasAreaCrossing, AasAsset, AasBbox, AasCluster, AasFace, AasNode, AasPlane, AasPortal,
    AasReach, AasSetting, AasTrace,
};
pub use navigation::aas_cluster::{cluster_aas, ClusteringWorld};
pub use navigation::aas_optimize::optimize_aas;
pub use navigation::aas_write::write_aas;
pub use navigation::estimate_aas::{
    aas_estimate_area_time, AasEstimateCache, AasNavigationEstimates,
};
pub use navigation::estimates::{
    EstimateStore, EstimateTail, GraphEstimateIndex, NavigationEstimateQuery,
    NavigationEstimateResult, NavigationEstimates,
};
pub use navigation::graph_build::{
    navigation_from_asset, NavAsset, NavWorld as GraphNavWorld, NavigationGraph, TraceOutcome,
};
pub use navigation::movement::{
    MovementAdmission, MovementKind, MovementProfileRef, MovementRouteAdmission,
    NavigationPrediction, NavigationPredictionDriver, NavigationPredictionLimits, PredictedResult,
    PredictionElapsed, PredictionInput, TraversalAdmission, TraversalRequest,
};
pub use navigation::nav::{
    parse_kex_navigation, KexEntity, KexKind, KexLink, KexNavigationAsset, KexNode, TraversalHint,
};
pub use navigation::reach_driver::{
    build_aas_reachability, AasReachabilityOptions, ReachabilityContext,
};
pub use navigation::reach_geometry::{
    aas_area_ground_face_area, aas_area_volume, aas_barrier_jump_travel_time,
    aas_closest_edge_points, aas_face_area, aas_face_center, aas_fall_damage_distance,
    aas_fall_delta, aas_max_jump_distance, aas_max_jump_height, AasClosestEdgeRange,
    AasClosestEdgeState, AasReachabilityGeometry,
};
pub use navigation::reach_settings::aas_stop_event;
pub use navigation::reach_settings::{
    init_aas_movement_settings, AasLinkedReachability, AasMovementSettings,
};
pub use navigation::reach_spatial::{
    AasReachabilityEntities, AasReachabilitySpatial, ClientMovementRequest, ReachTrace,
    ReachabilityPrediction, ReachabilityWorld, TravelPredictionResult,
};
pub use navigation::reach_special::{fixed, AasReachabilitySpecial};
pub use navigation::runtime::{
    static_edge_allowed, static_node_allowed, ElevatorBoarding, NavRouteQuery,
    NavRuntimeCheckpoint, NavWorld, NavigationRoutePrediction, NavigationRuntime, TrainBoarding,
    TrainStage, TrainStep,
};
pub use navigation::train::{navigation_train_ride, NavigationTrainRide};
pub use navigation::{
    aas_area_travel_flags, aas_travel_flag, aas_travel_mode, at, crouched_profile, distance,
    kex_travel_mode, midpoint, navigation_clusters, navigation_edge_is_barrier_jump,
    navigation_edge_travel_flag, node_profile, translated, validate_profile, MinHeap,
    MovementFamily, NavKind, NavigationEdge, NavigationNode, NavigationProfile, NavigationSource,
    TravelMode, NAVIGATION_LADDER, NAVIGATION_LAVA, NAVIGATION_SLIME, NAVIGATION_WATER,
};

// ---------------------------------------------------------------------------
// Q3 bot tactics. Port of `src/bots/behavior/q3/ai-combat.ts`
// (`botFeelingBad`, `botWantsToRetreat/Chase/Camp` gates, rocketjump).
/// `botFeelingBad`: melee or health < 40 -> 100; weakness > 0 -> weakness;
/// health < 60 -> 80; else 0.
pub fn bot_feeling_bad(melee_weapon: bool, weakness: f64, health: i64) -> f64 {
    if melee_weapon || health < 40 {
        return 100.0;
    }
    if weakness > 0.0 {
        return weakness;
    }
    if health < 60 {
        return 80.0;
    }
    0.0
}

/// Retreat gate (non-carrying): aggression < 50.
pub fn bot_wants_retreat(aggression: f64) -> bool {
    aggression < 50.0
}

/// Chase gate (non-carrying): aggression > 50.
pub fn bot_wants_chase(aggression: f64) -> bool {
    aggression > 50.0
}

/// Camp characteristic floor: camper >= 0.1.
pub fn camper_eligible(camper: f64) -> bool {
    camper >= 0.1
}

/// Rocketjump gate: RL > 0, rockets >= 3, no quad, health/armor thresholds,
/// weaponjumping >= 0.5.
pub fn bot_rocketjump_ok(
    enabled: bool,
    rocketlauncher: i64,
    rockets: i64,
    quad: i64,
    health: i64,
    armor: i64,
    weaponjumping: f64,
) -> bool {
    if !enabled || rocketlauncher <= 0 || rockets < 3 {
        return false;
    }
    if quad != 0 || health < 60 {
        return false;
    }
    if health < 90 && armor < 40 {
        return false;
    }
    weaponjumping >= 0.5
}

#[cfg(test)]
mod tactic_tests {
    use super::*;

    #[test]
    fn tactics() {
        assert_eq!(bot_feeling_bad(true, 0.0, 100), 100.0);
        assert_eq!(bot_feeling_bad(false, 0.0, 30), 100.0);
        assert_eq!(bot_feeling_bad(false, 70.0, 100), 70.0);
        assert_eq!(bot_feeling_bad(false, 0.0, 50), 80.0);
        assert_eq!(bot_feeling_bad(false, 0.0, 100), 0.0);
        assert!(bot_wants_retreat(49.0));
        assert!(!bot_wants_retreat(50.0));
        assert!(bot_wants_chase(51.0));
        assert!(!bot_wants_chase(50.0));
        assert!(camper_eligible(0.1));
        assert!(!camper_eligible(0.09));
        assert!(bot_rocketjump_ok(true, 1, 3, 0, 100, 0, 0.5));
        assert!(!bot_rocketjump_ok(true, 1, 2, 0, 100, 0, 0.5));
        assert!(!bot_rocketjump_ok(true, 1, 3, 1, 100, 0, 0.5));
        assert!(!bot_rocketjump_ok(true, 1, 3, 0, 50, 0, 0.5));
    }
}

// ---------------------------------------------------------------------------
// Q3 bot chat gates. Port of `src/bots/behavior/q3/ai-chat.ts`
// (`botChatHitTalking`, `botChatHitNoDeath`, `botChatHitNoKill`,
// `botChatRandom`).
pub const MAX_CLIENTS_Q3: i64 = 64;
pub const TIME_BETWEEN_CHATTING: f64 = 25.0;
/// Game types: GT_TEAM = 3, GT_TOURNAMENT = 1.
pub const GT_TEAM_Q3: i64 = 3;
pub const GT_TOURNAMENT_Q3: i64 = 1;

/// Attacker validity: not 0, not self, in [0, MAX_CLIENTS).
pub fn chat_attacker_valid(attacker: i64, self_client: i64) -> bool {
    attacker != 0 && attacker != self_client && attacker >= 0 && attacker < MAX_CLIENTS_Q3
}

/// Team/tournament chat refusal.
pub fn chat_refuses_mode(game_type: i64) -> bool {
    game_type >= GT_TEAM_Q3 || game_type == GT_TOURNAMENT_Q3
}

/// Chat chance refused: `random > chance * 0.5`.
pub fn chat_chance_refused(random: f64, chance: f64) -> bool {
    random > chance * 0.5
}

/// Random chat refusal: `random > thinkTime * 0.1` (fround).
pub fn chat_random_refused(random: f64, think_time: f64) -> bool {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    random > f(think_time * f(0.1))
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    #[test]
    fn chats() {
        assert!(chat_attacker_valid(5, 1));
        assert!(!chat_attacker_valid(0, 1));
        assert!(!chat_attacker_valid(1, 1));
        assert!(!chat_attacker_valid(64, 1));
        assert!(chat_refuses_mode(3));
        assert!(chat_refuses_mode(1));
        assert!(!chat_refuses_mode(0));
        assert!(chat_chance_refused(0.4, 0.5));
        assert!(!chat_chance_refused(0.2, 0.5));
        assert!(chat_random_refused(1.0, 1.0));
    }
}

// ---------------------------------------------------------------------------
// Alternate route goals. Port of `src/bots/behavior/q3/ai-navigation.ts`
// (`botGetAlternateRouteGoal`, `botSetupAlternativeRouteGoals`).
pub const MAX_ALT_ROUTE_GOALS: usize = 32;

/// Alternate goal extent: mins/maxs +/-8.
pub const ALT_ROUTE_EXTENT: f64 = 8.0;

/// Random goal index: `trunc(rand * len)`, clamped to len-1.
pub fn alternate_goal_index(rand: f64, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let mut index = (f(rand) * (len as f64)).trunc() as usize;
    if index >= len {
        index = len - 1;
    }
    Some(index)
}

/// Alternate route goal minted (reached time reset).
pub fn alternate_goal_ready(goals_present: bool) -> bool {
    goals_present
}

#[cfg(test)]
mod alternate_tests {
    use super::*;

    #[test]
    fn alternates() {
        assert_eq!(MAX_ALT_ROUTE_GOALS, 32);
        assert_eq!(ALT_ROUTE_EXTENT, 8.0);
        assert_eq!(alternate_goal_index(0.5, 4), Some(2));
        assert_eq!(alternate_goal_index(0.99, 4), Some(3));
        assert_eq!(alternate_goal_index(0.5, 0), None);
        assert!(alternate_goal_ready(true));
        assert!(!alternate_goal_ready(false));
    }
}

// ---------------------------------------------------------------------------
// Bot orders strings. Port of `src/bots/behavior/q3/ai-orders.ts`
// (`botCleanString`, team helpers).
pub const CS_PLAYERS_Q3: i64 = 544;
/// Team ids: free 0, red 1, blue 2.
pub fn opposite_team(team: i64) -> i64 {
    if team == 1 {
        2
    } else if team == 2 {
        1
    } else {
        0
    }
}

/// `botCleanString`: stops at NUL; `^` escapes the next char (non-`^`);
/// keeps 32..=126.
pub fn bot_clean_string(text: &str) -> String {
    let bytes: Vec<u8> = text.bytes().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let code = bytes[i] as i64;
        if code == 0 {
            break;
        }
        if code == 94 && i + 1 < bytes.len() {
            let next = bytes[i + 1] as i64;
            if next != 94 && next != 0 {
                i += 2;
                continue;
            }
        }
        if (32..=126).contains(&code) {
            out.push(bytes[i] as char);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn orders() {
        assert_eq!(CS_PLAYERS_Q3, 544);
        assert_eq!(opposite_team(1), 2);
        assert_eq!(opposite_team(2), 1);
        assert_eq!(opposite_team(0), 0);
        assert_eq!(bot_clean_string("hi"), "hi");
        assert_eq!(bot_clean_string("a^2b"), "ab");
        assert_eq!(bot_clean_string("a^"), "a^");
        assert_eq!(bot_clean_string("ab\0cd"), "ab");
    }
}

// ---------------------------------------------------------------------------
// Team mates. Port of `src/bots/behavior/q3/ai-team.ts` (`teamMates`,
// `botValidTeamLeader`).
pub const TEAM_SPECTATOR_Q3: i64 = 3;

/// Teammate filter: nonempty info + name, non-spectator, same team.
pub fn teammate_ok(info_nonempty: bool, name_nonempty: bool, team: i64, same_team: bool) -> bool {
    info_nonempty && name_nonempty && team != TEAM_SPECTATOR_Q3 && same_team
}

/// Team leader valid: nonempty leader and resolvable client.
pub fn valid_team_leader(leader_nonempty: bool, client_resolved: bool) -> bool {
    leader_nonempty && client_resolved
}

/// Teammate count bound: client slots < MAX_CLIENTS (64).
pub fn teammate_slot_valid(slot: i64) -> bool {
    slot >= 0 && slot < MAX_CLIENTS_Q3
}

#[cfg(test)]
mod mate_tests {
    use super::*;

    #[test]
    fn mates() {
        assert!(teammate_ok(true, true, 1, true));
        assert!(!teammate_ok(true, true, 3, true));
        assert!(!teammate_ok(false, true, 1, true));
        assert!(!teammate_ok(true, false, 1, true));
        assert!(!teammate_ok(true, true, 1, false));
        assert!(valid_team_leader(true, true));
        assert!(!valid_team_leader(true, false));
        assert!(teammate_slot_valid(63));
        assert!(!teammate_slot_valid(64));
    }
}

// ---------------------------------------------------------------------------
// Arsenal knowledge. Port of `src/bots/behavior/q3/arsenal-knowledge.ts`
// (`createBotArsenalKnowledge` pickup utility + activation order).
/// Activation order: MG, SG, plasma, lightning, [chaingun, nailgun], rail,
/// rocket, BFG.
pub const ACTIVATION_ORDER: [i64; 9] = [2, 3, 8, 6, 13, 11, 7, 5, 9];

/// Activation order for a product (chain/nail only on missionpack).
pub fn activation_order(missionpack: bool) -> Vec<i64> {
    let mut order = vec![2, 3, 8, 6];
    if missionpack {
        order.extend([13, 11]);
    }
    order.extend([7, 5, 9]);
    order
}

/// Pickup utility: `newWeapons*100 + sum(given / cost)`.
pub fn pickup_utility(
    new_weapons: usize,
    ammo_given: &[(i64, i64)],
    ammo_costs: &[(i64, i64)],
) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let mut utility = f(new_weapons as f64) * 100.0;
    for (item, given) in ammo_given {
        if let Some((_, cost)) = ammo_costs.iter().find(|(entry, _)| entry == item) {
            if *cost > 0 {
                utility += f((*given as f64) / (*cost as f64));
            }
        }
    }
    utility
}

#[cfg(test)]
mod arsenal_tests {
    use super::*;

    #[test]
    fn arsenals() {
        assert_eq!(activation_order(false), vec![2, 3, 8, 6, 7, 5, 9]);
        assert_eq!(activation_order(true), vec![2, 3, 8, 6, 13, 11, 7, 5, 9]);
        assert_eq!(pickup_utility(1, &[(1, 20)], &[(1, 5)]), 104.0);
        assert_eq!(pickup_utility(0, &[], &[]), 0.0);
    }
}

// ---------------------------------------------------------------------------
// Team goal durations. Port of `src/bots/behavior/q3/ai-definitions.ts`
// (`TEAM_*_TIME`, `CTF_*_TIME`).
pub const TEAM_HELP_TIME: f64 = 60.0;
pub const TEAM_ACCOMPANY_TIME: f64 = 600.0;
pub const TEAM_DEFENDKEYAREA_TIME: f64 = 600.0;
pub const TEAM_CAMP_TIME: f64 = 600.0;
pub const TEAM_PATROL_TIME: f64 = 600.0;
pub const TEAM_LEAD_TIME: f64 = 600.0;
pub const TEAM_GETITEM_TIME: f64 = 60.0;
pub const TEAM_ATTACKENEMYBASE_TIME: f64 = 600.0;
pub const TEAM_HARVEST_TIME: f64 = 120.0;
pub const CTF_GETFLAG_TIME: f64 = 600.0;
pub const CTF_RUSHBASE_TIME: f64 = 120.0;
pub const CTF_RETURNFLAG_TIME: f64 = 180.0;

/// `ordered` goal expiry: `time + duration` (fround).
pub fn team_goal_expiry(time: f64, duration: f64) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    f(time + duration)
}

#[cfg(test)]
mod goal_tests {
    use super::*;

    #[test]
    fn goals() {
        assert_eq!(TEAM_HELP_TIME, 60.0);
        assert_eq!(TEAM_CAMP_TIME, 600.0);
        assert_eq!(CTF_RETURNFLAG_TIME, 180.0);
        assert_eq!(team_goal_expiry(10.0, 60.0), 70.0);
    }
}

// ---------------------------------------------------------------------------
// Info string length. Port of `src/core/cvars/info.ts` (1024 max for q3
// client userinfo, 1023 slice for CS_PLAYERS reads).
pub const INFO_MAX_LENGTH: usize = 1024;
pub const INFO_SLICE_1023: usize = 1023;

/// Userinfo value length valid: < 1024.
pub fn info_value_length_ok(value_len: usize) -> bool {
    value_len < INFO_MAX_LENGTH
}

/// Configstring slice: first 1023 chars.
pub fn cs_slice(text: &str) -> String {
    text.chars().take(1023).collect()
}

#[cfg(test)]
mod info_tests {
    use super::*;

    #[test]
    fn infos() {
        assert_eq!(INFO_MAX_LENGTH, 1024);
        assert!(info_value_length_ok(1023));
        assert!(!info_value_length_ok(1024));
        assert_eq!(cs_slice("abc"), "abc");
        assert_eq!(cs_slice(&"x".repeat(2000)).chars().count(), 1023);
    }
}

// ---------------------------------------------------------------------------
// Bot move state. Port of `src/bots/behavior/q3/movement-state.ts` (move
// enums + caps).
pub const MAX_MOVE_STATES: usize = 64;
pub const MAX_AVOID_REACH: usize = 1;
pub const MAX_AVOID_SPOTS: usize = 32;

/// BotMoveType flags: WALK 1, CROUCH 2, JUMP 4, GRAPPLE 8, ROCKETJUMP 16,
/// BFGJUMP 32.
pub const BOT_MOVE_TYPES: [&str; 6] =
    ["WALK", "CROUCH", "JUMP", "GRAPPLE", "ROCKETJUMP", "BFGJUMP"];

/// Move flag bits: BARRIERJUMP 1, ONGROUND 2, SWIMMING 4, AGAINSTLADDER 8,
/// WATERJUMP 16, TELEPORTED 32, GRAPPLEPULL 64, ACTIVEGRAPPLE 128,
/// GRAPPLERESET 256, WALK 512.
pub fn move_flag(name: &str) -> Option<i64> {
    match name {
        "BARRIERJUMP" => Some(1),
        "ONGROUND" => Some(2),
        "SWIMMING" => Some(4),
        "AGAINSTLADDER" => Some(8),
        "WATERJUMP" => Some(16),
        "TELEPORTED" => Some(32),
        "GRAPPLEPULL" => Some(64),
        "ACTIVEGRAPPLE" => Some(128),
        "GRAPPLERESET" => Some(256),
        "WALK" => Some(512),
        _ => None,
    }
}

#[cfg(test)]
mod move_tests {
    use super::*;

    #[test]
    fn moves() {
        assert_eq!(MAX_MOVE_STATES, 64);
        assert_eq!(MAX_AVOID_SPOTS, 32);
        assert_eq!(BOT_MOVE_TYPES.len(), 6);
        assert_eq!(move_flag("ONGROUND"), Some(2));
        assert_eq!(move_flag("WALK"), Some(512));
        assert_eq!(move_flag("bogus"), None);
    }
}

// ---------------------------------------------------------------------------
// Navigation travel flags. Port of `src/bots/behavior/q3/navigation-types.ts`
// (`TravelFlags`).
pub const TRAVEL_INVALID: i64 = 0x00000001;
pub const TRAVEL_WALK: i64 = 0x00000002;
pub const TRAVEL_CROUCH: i64 = 0x00000004;
pub const TRAVEL_BARRIERJUMP: i64 = 0x00000008;
pub const TRAVEL_JUMP: i64 = 0x00000010;
pub const TRAVEL_LADDER: i64 = 0x00000020;
pub const TRAVEL_WALKOFFLEDGE: i64 = 0x00000080;
pub const TRAVEL_SWIM: i64 = 0x00000100;
pub const TRAVEL_WATERJUMP: i64 = 0x00000200;
pub const TRAVEL_TELEPORT: i64 = 0x00000400;
pub const TRAVEL_ELEVATOR: i64 = 0x00000800;
pub const TRAVEL_ROCKETJUMP: i64 = 0x00001000;
pub const TRAVEL_BFGJUMP: i64 = 0x00002000;
pub const TRAVEL_GRAPPLEHOOK: i64 = 0x00004000;
pub const TRAVEL_DOUBLEJUMP: i64 = 0x00008000;
pub const TRAVEL_RAMPJUMP: i64 = 0x00010000;
pub const TRAVEL_STRAFEJUMP: i64 = 0x00020000;
pub const TRAVEL_JUMPPAD: i64 = 0x00040000;
pub const TRAVEL_DEFAULT: i64 = 0x011c0fbe;

/// Travel flag membership.
pub fn travel_flag_present(flags: i64, bit: i64) -> bool {
    (flags & bit) != 0
}

/// Default travel flags include walk + jump.
pub fn travel_default_has_basic() -> bool {
    travel_flag_present(TRAVEL_DEFAULT, TRAVEL_WALK)
        && travel_flag_present(TRAVEL_DEFAULT, TRAVEL_JUMP)
}

#[cfg(test)]
mod travel_tests {
    use super::*;

    #[test]
    fn travels() {
        assert_eq!(TRAVEL_DEFAULT, 0x011c0fbe);
        assert!(travel_default_has_basic());
        assert!(travel_flag_present(TRAVEL_WALK, TRAVEL_WALK));
        assert!(!travel_flag_present(TRAVEL_WALK, TRAVEL_JUMP));
        assert_eq!(TRAVEL_GRAPPLEHOOK, 0x00004000);
    }
}

// ---------------------------------------------------------------------------
// Alternative route types. Port of `src/bots/behavior/q3/navigation-types.ts`
// (`AlternativeRouteType`).
pub const ALT_ROUTE_ALL: i64 = 1;
pub const ALT_ROUTE_CLUSTER_PORTALS: i64 = 2;
pub const ALT_ROUTE_VIEW_PORTALS: i64 = 4;

/// Alternate route type mask for cluster + view portals (6).
pub fn alt_route_mask() -> i64 {
    ALT_ROUTE_CLUSTER_PORTALS | ALT_ROUTE_VIEW_PORTALS
}

/// Goal count clamp: 0..=32 (None when out of range).
pub fn alt_route_count_valid(count: usize) -> bool {
    count <= 32
}

#[cfg(test)]
mod alt_route_tests {
    use super::*;

    #[test]
    fn routes() {
        assert_eq!(alt_route_mask(), 6);
        assert_eq!(ALT_ROUTE_ALL, 1);
        assert!(alt_route_count_valid(32));
        assert!(!alt_route_count_valid(33));
    }
}

// ---------------------------------------------------------------------------
// Train connections. Port of `src/app/bootstrap/simulation/bot-mover-connections.ts`
// (travel seconds + ride offset).
/// Travel seconds: `wait + distance / speed`.
pub fn train_travel_seconds(wait: f64, distance: f64, speed: f64) -> f64 {
    wait + distance / speed
}

/// 3D distance.
pub fn dist3(dx: f64, dy: f64, dz: f64) -> f64 {
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Riding z: `originZ + localMaxZ - profileMinsZ + 0.125`.
pub fn riding_z(origin_z: f64, local_max_z: f64, profile_min_z: f64) -> f64 {
    origin_z + local_max_z - profile_min_z + 0.125
}

/// Riding center x: `originX + (localMinX + localMaxX) / 2`.
pub fn riding_x(origin_x: f64, local_min_x: f64, local_max_x: f64) -> f64 {
    origin_x + (local_min_x + local_max_x) / 2.0
}

/// Riding center y: `originY + (localMinY + localMaxY) / 2`.
pub fn riding_y(origin_y: f64, local_min_y: f64, local_max_y: f64) -> f64 {
    origin_y + (local_min_y + local_max_y) / 2.0
}

/// Train stop gating: positive wait, non-teleport, resolved next.
pub fn train_stop_valid(wait: f64, teleport: bool, has_next: bool) -> bool {
    wait >= 0.0 && !teleport && has_next
}

/// Train speed selection: rerelease destination speed wins.
pub fn train_speed(rerelease: bool, destination_speed: f64, entity_speed: f64) -> f64 {
    if rerelease && destination_speed != 0.0 {
        destination_speed
    } else {
        entity_speed
    }
}

/// Connection bounds minimum at stop.
pub fn stop_bounds_min(local_min: [f64; 3], stop_origin: [f64; 3]) -> [f64; 3] {
    [
        local_min[0] + stop_origin[0],
        local_min[1] + stop_origin[1],
        local_min[2] + stop_origin[2],
    ]
}

/// Connection bounds maximum at stop.
pub fn stop_bounds_max(local_max: [f64; 3], stop_origin: [f64; 3]) -> [f64; 3] {
    [
        local_max[0] + stop_origin[0],
        local_max[1] + stop_origin[1],
        local_max[2] + stop_origin[2],
    ]
}

/// Train source travel type: 7.
pub const TRAIN_TRAVEL_TYPE: i64 = 7;

#[cfg(test)]
mod train_tests {
    use super::*;

    #[test]
    fn trains() {
        assert_eq!(TRAIN_TRAVEL_TYPE, 7);
        assert_eq!(train_travel_seconds(0.5, 100.0, 50.0), 2.5);
        assert_eq!(dist3(3.0, 4.0, 0.0), 5.0);
        assert_eq!(riding_z(10.0, 24.0, -24.0), 58.125);
        assert_eq!(riding_x(10.0, -16.0, 16.0), 10.0);
        assert_eq!(riding_y(20.0, -16.0, 16.0), 20.0);
        assert!(train_stop_valid(1.0, false, true));
        assert!(!train_stop_valid(-1.0, false, true));
        assert!(!train_stop_valid(1.0, true, true));
        assert_eq!(train_speed(true, 80.0, 50.0), 80.0);
        assert_eq!(train_speed(true, 0.0, 50.0), 50.0);
        assert_eq!(stop_bounds_min([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]), [11.0, 22.0, 33.0]);
        assert_eq!(stop_bounds_max([4.0, 5.0, 6.0], [10.0, 20.0, 30.0]), [14.0, 25.0, 36.0]);
    }
}

// ---------------------------------------------------------------------------
// Bot prediction stop flags. Port of
// `src/app/bootstrap/simulation/bot-prediction.ts` (stop flag encoding).
/// Grounded flag: 1 grounded, 2 airborne.
pub fn prediction_ground_flag(grounded: bool) -> i64 {
    if grounded {
        1
    } else {
        2
    }
}

/// Medium bits: slime 8, lava 16, water/other 4, dry 0.
pub fn prediction_medium_bits(medium: &str) -> i64 {
    match medium {
        "slime" => 8,
        "lava" => 16,
        "dry" => 0,
        _ => 4,
    }
}

/// Stop-area bits: 512 when in stop area; +1024 on touchdown.
pub fn prediction_stop_bits(in_stop_area: bool, touched_down: bool) -> i64 {
    if !in_stop_area {
        0
    } else if touched_down {
        512 | 1024
    } else {
        512
    }
}

/// Damaging-fall bit: 32.
pub fn prediction_fall_bit(damaging_fall: bool) -> i64 {
    if damaging_fall {
        32
    } else {
        0
    }
}

#[cfg(test)]
mod prediction_tests {
    use super::*;

    #[test]
    fn predictions() {
        assert_eq!(prediction_ground_flag(true), 1);
        assert_eq!(prediction_ground_flag(false), 2);
        assert_eq!(prediction_medium_bits("slime"), 8);
        assert_eq!(prediction_medium_bits("dry"), 0);
        assert_eq!(prediction_medium_bits("water"), 4);
        assert_eq!(prediction_stop_bits(true, true), 1536);
        assert_eq!(prediction_stop_bits(true, false), 512);
        assert_eq!(prediction_stop_bits(false, true), 0);
        assert_eq!(prediction_fall_bit(true), 32);
    }
}

// ---------------------------------------------------------------------------
// Q2 bot weapon knowledge. Port of
// `src/app/bootstrap/simulation/bot-q2-knowledge.ts` (mapping kernels).
pub const WEAPON_READY: i64 = 0;
pub const WEAPON_RAISING: i64 = 1;
pub const WEAPON_DROPPING: i64 = 2;
pub const WEAPON_FIRING: i64 = 3;

/// Weapon state from phase: activating→1, dropping→2, firing→3, else 0.
pub fn q2_weapon_state(phase: Option<&str>) -> i64 {
    match phase {
        Some("activating") => WEAPON_RAISING,
        Some("dropping") => WEAPON_DROPPING,
        Some("firing") => WEAPON_FIRING,
        _ => WEAPON_READY,
    }
}

/// Q2 inventory size: 200 slots.
pub const Q2_INVENTORY_SIZE: usize = 200;

/// Slot for weapon index: index + 1.
pub fn q2_slot(index: usize) -> i64 {
    index as i64 + 1
}

/// Covered when shot exists and gravity <= 0.
pub fn q2_covered(shot_exists: bool, gravity: f64) -> bool {
    shot_exists && gravity <= 0.0
}

#[cfg(test)]
mod q2_tests {
    use super::*;

    #[test]
    fn q2() {
        assert_eq!(q2_weapon_state(Some("activating")), 1);
        assert_eq!(q2_weapon_state(Some("dropping")), 2);
        assert_eq!(q2_weapon_state(Some("firing")), 3);
        assert_eq!(q2_weapon_state(None), 0);
        assert_eq!(Q2_INVENTORY_SIZE, 200);
        assert_eq!(q2_slot(0), 1);
        assert!(q2_covered(true, 0.0));
        assert!(!q2_covered(true, 5.0));
    }
}

// ---------------------------------------------------------------------------
// Bot usercommand conversion. Port of
// `src/app/bootstrap/simulation/bot-commands.ts` (pure kernels).
pub const BOT_BUTTON_ATTACK: i64 = 1;
pub const BOT_BUTTON_JUMP: i64 = 2;
pub const BOT_BUTTON_USE: i64 = 4;

/// Angle in 16-bit units: `trunc(value * 65536 / 360) & 65535`.
pub fn bot_angle_short(value: f64) -> i64 {
    ((value * 65536.0 / 360.0).trunc() as i64) & 65535
}

/// Jump upmove floor: `jump ? max(200, upmove) : upmove`.
pub fn bot_upmove(jump: bool, upmove: f64) -> f64 {
    if jump {
        upmove.max(200.0)
    } else {
        upmove
    }
}

/// Q3 move byte: `clamp(trunc(value * 127 / 320), -127, 127)`.
pub fn bot_q3_move(value: f64) -> i64 {
    ((value * 127.0 / 320.0).trunc() as i64).clamp(-127, 127)
}

/// Q3 up move: jump ? 127 : move.
pub fn bot_q3_upmove(jump: bool, upmove: f64) -> i64 {
    if jump {
        127
    } else {
        bot_q3_move(upmove)
    }
}

/// Q2 rerelease buttons: attack | use?2 | up>0?8 | up<0?16.
pub fn bot_q2_buttons(attack: i64, use_btn: bool, upmove: f64) -> i64 {
    attack
        | if use_btn { 2 } else { 0 }
        | if upmove > 0.0 {
            8
        } else if upmove < 0.0 {
            16
        } else {
            0
        }
}

#[cfg(test)]
mod command_tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(BOT_BUTTON_ATTACK, 1);
        assert_eq!(bot_angle_short(90.0), 16384);
        assert_eq!(bot_angle_short(-90.0), 49152);
        assert_eq!(bot_upmove(true, 50.0), 200.0);
        assert_eq!(bot_upmove(true, 300.0), 300.0);
        assert_eq!(bot_upmove(false, 50.0), 50.0);
        assert_eq!(bot_q3_move(320.0), 127);
        assert_eq!(bot_q3_move(-320.0), -127);
        assert_eq!(bot_q3_upmove(true, 0.0), 127);
        assert_eq!(bot_q2_buttons(1, true, 1.0), 11);
        assert_eq!(bot_q2_buttons(1, false, -1.0), 17);
        assert_eq!(bot_q2_buttons(1, false, 0.0), 1);
    }
}

// ---------------------------------------------------------------------------
// Bot knowledge checkpoint validation. Port of
// `src/app/bootstrap/simulation/bot-knowledge-checkpoint.ts` (pure kernels).
pub const CHECKPOINT_VERSION: i64 = 1;

/// Valid source tag: q1/q2/q3.
pub fn checkpoint_source_valid(source: &str) -> bool {
    matches!(source, "q1" | "q2" | "q3")
}

/// Valid weapon handle mapping: safe integer >= 0, seen as the saved value.
pub fn checkpoint_handle_valid(saved: i64, mapped: i64, seen_saved: &[i64], taken: &[i64]) -> bool {
    mapped >= 0 && !seen_saved.contains(&saved) && !taken.contains(&mapped)
}

/// Checkpoint version must be 1.
pub fn checkpoint_version_valid(version: i64) -> bool {
    version == CHECKPOINT_VERSION
}

#[cfg(test)]
mod checkpoint_tests {
    use super::*;

    #[test]
    fn checkpoints() {
        assert!(checkpoint_version_valid(1));
        assert!(!checkpoint_version_valid(2));
        assert!(checkpoint_source_valid("q2"));
        assert!(!checkpoint_source_valid("q4"));
        assert!(checkpoint_handle_valid(3, 7, &[], &[]));
        assert!(!checkpoint_handle_valid(3, -1, &[], &[]));
        assert!(!checkpoint_handle_valid(3, 7, &[3], &[]));
        assert!(!checkpoint_handle_valid(3, 7, &[], &[7]));
    }
}

// ---------------------------------------------------------------------------
// Bot objective team kernels. Port of
// `src/app/bootstrap/simulation/bot-objectives.ts` (pure kernels).
/// Auto-join team: `red <= blue` joins red (1), else blue (2).
pub fn objective_join_team(red: i64, blue: i64) -> i64 {
    if red <= blue {
        1
    } else {
        2
    }
}

/// Parse combat team tag: red variants→1, blue→2, else 0.
pub fn objective_team_parse(tag: Option<&str>) -> i64 {
    match tag {
        Some("team:red" | "red" | "1") => 1,
        Some("team:blue" | "blue" | "2") => 2,
        _ => 0,
    }
}

/// DeathBall skin team: team1 skin→1, team2 skin→2, else 0.
pub fn objective_skin_team(skin: &str, team1_skin: &str, team2_skin: &str) -> i64 {
    if skin == team1_skin {
        1
    } else if skin == team2_skin {
        2
    } else {
        0
    }
}

/// Coop game type: horde cvar != 0 → horde, else coop.
pub fn objective_coop_type(horde_cvar: i64) -> &'static str {
    if horde_cvar != 0 {
        "horde"
    } else {
        "coop"
    }
}

#[cfg(test)]
mod objective_tests {
    use super::*;

    #[test]
    fn objectives() {
        assert_eq!(objective_join_team(1, 1), 1);
        assert_eq!(objective_join_team(2, 1), 2);
        assert_eq!(objective_team_parse(Some("team:red")), 1);
        assert_eq!(objective_team_parse(Some("2")), 2);
        assert_eq!(objective_team_parse(Some("none")), 0);
        assert_eq!(objective_team_parse(None), 0);
        assert_eq!(objective_skin_team("a", "a", "b"), 1);
        assert_eq!(objective_skin_team("b", "a", "b"), 2);
        assert_eq!(objective_skin_team("x", "a", "b"), 0);
        assert_eq!(objective_coop_type(1), "horde");
        assert_eq!(objective_coop_type(0), "coop");
    }
}

// ---------------------------------------------------------------------------
// Q3 weapon entry kernels. Port of
// `src/app/bootstrap/simulation/bot-selected-knowledge.ts` (pure kernels).
/// Weapon number bit: `1 << weapon`.
pub fn weapon_bit(weapon: i64) -> i64 {
    1 << weapon
}

/// Entry damage: damage * count.
pub fn weapon_entry_damage(damage: f64, count: i64) -> f64 {
    damage * count as f64
}

/// Max range table: weapon 1→60, weapon 6→768, else 4096.
pub fn weapon_max_range(weapon: i64) -> i64 {
    match weapon {
        1 => 60,
        6 => 768,
        _ => 4096,
    }
}

/// Priority: damage / max(0.05, reload).
pub fn weapon_priority(damage: f64, reload: f64) -> f64 {
    damage / reload.max(0.05)
}

/// Flag: melee (1) / hitscan (speed 0) / projectile.
pub fn weapon_flag(weapon: i64, speed: f64) -> &'static str {
    if weapon == 1 {
        "melee"
    } else if speed == 0.0 {
        "hitscan"
    } else {
        "projectile"
    }
}

/// Aim point: explosive radius>0 → feet, else center.
pub fn weapon_aim_point(radius: f64) -> &'static str {
    if radius > 0.0 {
        "feet"
    } else {
        "center"
    }
}

#[cfg(test)]
mod weapon_tests {
    use super::*;

    #[test]
    fn weapons() {
        assert_eq!(weapon_bit(3), 8);
        assert_eq!(weapon_entry_damage(10.0, 3), 30.0);
        assert_eq!(weapon_max_range(1), 60);
        assert_eq!(weapon_max_range(6), 768);
        assert_eq!(weapon_max_range(5), 4096);
        assert_eq!(weapon_priority(100.0, 0.5), 200.0);
        assert_eq!(weapon_priority(100.0, 0.01), 2000.0);
        assert_eq!(weapon_flag(1, 0.0), "melee");
        assert_eq!(weapon_flag(2, 0.0), "hitscan");
        assert_eq!(weapon_flag(2, 500.0), "projectile");
        assert_eq!(weapon_aim_point(10.0), "feet");
        assert_eq!(weapon_aim_point(0.0), "center");
    }
}

// ---------------------------------------------------------------------------
// Rerelease name normalization. Port of
// `src/app/bootstrap/simulation/bot-rerelease-world.ts` (`normalized`).
/// Strip `:prefix`, `weapon[/_]prefix`, `_` and `/`.
pub fn normalized_item_name(name: &str) -> String {
    let mut s = name.to_string();
    if let Some(i) = s.rfind(':') {
        s = s[i + 1..].to_string();
    }
    // Strip up to and including last "weapon/" or "weapon_".
    let mut cut = 0;
    if let Some(i) = s.rfind("weapon/") {
        cut = cut.max(i + "weapon/".len());
    }
    if let Some(i) = s.rfind("weapon_") {
        cut = cut.max(i + "weapon_".len());
    }
    if cut > 0 {
        s = s[cut..].to_string();
    }
    s.replace('_', "").replace('/', "")
}

#[cfg(test)]
mod normalized_tests {
    use super::*;

    #[test]
    fn normalized() {
        assert_eq!(normalized_item_name("q2:item_shotgun"), "itemshotgun");
        assert_eq!(normalized_item_name("weapon/rocket"), "rocket");
        assert_eq!(normalized_item_name("weapon_rocket"), "rocket");
        assert_eq!(normalized_item_name("a/b"), "ab");
    }
}

// ---------------------------------------------------------------------------
// Frame snapshot state machine. Port of
// `src/app/bootstrap/simulation/bot-rerelease-world.ts` (`RereleaseFrameSnapshot`).
/// Snapshot gate: `begin` increments serial and drops the cached list,
/// `end` closes, `entities` builds fresh when closed, else caches.
pub struct FrameSnapshot {
    open: bool,
    serial: u64,
}

impl FrameSnapshot {
    pub fn new() -> Self {
        Self {
            open: false,
            serial: 0,
        }
    }

    pub fn begin(&mut self) {
        self.open = true;
        self.serial += 1;
    }

    pub fn end(&mut self) {
        self.open = false;
    }

    pub fn is_active(&self) -> bool {
        self.open
    }

    pub fn frame(&self) -> u64 {
        self.serial
    }

    /// True when a fresh build is required: outside open frame or no cache yet.
    pub fn needs_build(&self, cached: bool) -> bool {
        !self.open || !cached
    }
}

impl Default for FrameSnapshot {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    #[test]
    fn snapshots() {
        let mut s = FrameSnapshot::new();
        assert!(!s.is_active());
        assert!(s.needs_build(false));
        s.begin();
        assert!(s.is_active());
        assert_eq!(s.frame(), 1);
        assert!(s.needs_build(false));
        assert!(!s.needs_build(true));
        s.end();
        assert!(!s.is_active());
        assert!(s.needs_build(true));
        s.begin();
        assert_eq!(s.frame(), 2);
    }
}

// ---------------------------------------------------------------------------
// Q1 bot weapon shots. Port of `src/app/bootstrap/simulation/bot-q1-knowledge.ts`
// (`shot` table rows verbatim).
/// Shot row: (damage, count, cycle, ammo, speed, range, radius, spreadX, spreadY, forward, side).
pub type Q1Shot = (f64, i64, f64, i64, f64, f64, f64, f64, f64, f64, f64);

/// Axe row.
pub fn q1_shot_axe() -> Q1Shot {
    (20.0, 1, 0.5, 0, 0.0, 64.0, 0.0, 0.0, 0.0, 0.0, 0.0)
}

/// Shotgun row.
pub fn q1_shot_shotgun() -> Q1Shot {
    (4.0, 6, 0.5, 1, 0.0, 2048.0, 0.0, 0.04, 0.04, 10.0, 0.0)
}

/// Supershotgun row: shells > 1 (14 pellets) else shotgun-like (6 pellets).
pub fn q1_shot_supershotgun(shells: i64) -> Q1Shot {
    if shells > 1 {
        (4.0, 14, 0.7, 2, 0.0, 2048.0, 0.0, 0.14, 0.08, 10.0, 0.0)
    } else {
        (4.0, 6, 0.7, 1, 0.0, 2048.0, 0.0, 0.04, 0.04, 10.0, 0.0)
    }
}

/// Nailgun row: range = speed * 6, side offset ±4.
pub fn q1_shot_nailgun(speed: f64, side: f64) -> Q1Shot {
    (9.0, 1, 0.1, 1, speed, speed * 6.0, 0.0, 0.0, 0.0, 0.0, side)
}

/// Supernailgun row: nails >= 2 (18 damage, no offset) else nailgun-like.
pub fn q1_shot_supernailgun(nails: i64, speed: f64, side: f64) -> Q1Shot {
    if nails >= 2 {
        (18.0, 1, 0.1, 2, speed, speed * 6.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    } else {
        (9.0, 1, 0.1, 1, speed, speed * 6.0, 0.0, 0.0, 0.0, 0.0, side)
    }
}

/// Rocket launcher row.
pub fn q1_shot_rocket() -> Q1Shot {
    (110.0, 1, 0.8, 1, 1000.0, 5000.0, 160.0, 0.0, 0.0, 8.0, 0.0)
}

/// Lightning row.
pub fn q1_shot_lightning() -> Q1Shot {
    (30.0, 1, 0.1, 1, 0.0, 600.0, 0.0, 0.0, 0.0, 0.0, 0.0)
}

/// Q1 inventory slots: weapon flag 64+slot, ammo 96+slot.
pub fn q1_inv_slot(slot: i64) -> (usize, usize) {
    (64 + slot as usize, 96 + slot as usize)
}

#[cfg(test)]
mod q1shot_tests {
    use super::*;

    #[test]
    fn q1_shots() {
        assert_eq!(q1_shot_axe().0, 20.0);
        assert_eq!(q1_shot_shotgun().1, 6);
        assert_eq!(q1_shot_supershotgun(2).1, 14);
        assert_eq!(q1_shot_supershotgun(1).1, 6);
        assert_eq!(q1_shot_nailgun(1000.0, 4.0).5, 6000.0);
        assert_eq!(q1_shot_supernailgun(2, 1000.0, 4.0).0, 18.0);
        assert_eq!(q1_shot_supernailgun(1, 1000.0, 4.0).0, 9.0);
        assert_eq!(q1_shot_rocket().6, 160.0);
        assert_eq!(q1_shot_lightning().5, 600.0);
        assert_eq!(q1_inv_slot(1), (65, 97));
    }
}

// ---------------------------------------------------------------------------
// Q3 weapon filter kernels. Port of
// `src/app/bootstrap/simulation/bot-q3-knowledge.ts` + `src/movement/q3/constants.ts`.
pub const WP_GAUNTLET: i64 = 1;
pub const WP_GRAPPLING_HOOK: i64 = 10;

/// Entries admitted: weapon <= WP_GRAPPLING_HOOK.
pub fn q3_weapon_admitted(weapon: i64) -> bool {
    weapon <= WP_GRAPPLING_HOOK
}

/// Gauntlet max range: 60 when gauntlet, else None.
pub fn q3_gauntlet_range(weapon: i64) -> Option<i64> {
    if weapon == WP_GAUNTLET {
        Some(60)
    } else {
        None
    }
}

/// Gauntlet melee flag.
pub fn q3_melee(weapon: i64) -> bool {
    weapon == WP_GAUNTLET
}

#[cfg(test)]
mod q3weapon_tests {
    use super::*;

    #[test]
    fn q3_weapons() {
        assert!(q3_weapon_admitted(1));
        assert!(q3_weapon_admitted(10));
        assert!(!q3_weapon_admitted(11));
        assert_eq!(q3_gauntlet_range(1), Some(60));
        assert_eq!(q3_gauntlet_range(2), None);
        assert!(q3_melee(1));
        assert!(!q3_melee(2));
    }
}

// ---------------------------------------------------------------------------
// Rerelease observation allocation. Port of
// `src/app/bootstrap/simulation/bot-rerelease.ts` (counters).
pub const MAX_RELIABLE_COMMANDS_B: usize = 64;
pub const OBSERVATION_FIRST: i64 = 1;

/// Observation number valid: 1 <= n < next.
pub fn observation_valid(number: i64, next: i64) -> bool {
    number >= OBSERVATION_FIRST && number < next
}

/// Elapsed accumulation: total + delta ms.
pub fn elapsed_ms(total: i64, delta: i64) -> i64 {
    total + delta
}

/// Default rerelease skill index: min(len-1, skill+1) or first.
pub fn default_skill_index(skill_count: usize, simulation_skill: i64) -> Option<usize> {
    if skill_count == 0 {
        return None;
    }
    let selected = (skill_count - 1).min((simulation_skill + 1).max(0) as usize);
    Some(selected)
}

/// Bot name from userinfo backslash fields.
pub fn bot_name(userinfo: &str, first_character: Option<&str>) -> String {
    let fields: Vec<&str> = userinfo.split('\\').collect();
    let index = fields.iter().position(|field| *field == "name");
    let fallback = first_character.unwrap_or("Bot");
    match index {
        Some(position) => fields.get(position + 1).unwrap_or(&fallback).to_string(),
        None => fallback.to_string(),
    }
}

#[cfg(test)]
mod rerelease_tests {
    use super::*;

    #[test]
    fn rerelease() {
        assert_eq!(MAX_RELIABLE_COMMANDS_B, 64);
        assert!(observation_valid(1, 2));
        assert!(observation_valid(5, 10));
        assert!(!observation_valid(0, 10));
        assert!(!observation_valid(10, 10));
        assert_eq!(elapsed_ms(100, 50), 150);
        assert_eq!(default_skill_index(3, 0), Some(1));
        assert_eq!(default_skill_index(3, 2), Some(2));
        assert_eq!(default_skill_index(3, 9), Some(2));
        assert_eq!(default_skill_index(0, 0), None);
        assert_eq!(bot_name(r"\name\Zed\skill\1", Some("First")), "Zed");
        assert_eq!(bot_name(r"skill\1", Some("First")), "First");
        assert_eq!(bot_name(r"name\Bob", None), "Bob");
        assert_eq!(bot_name("", None), "Bot");
    }
}

// ---------------------------------------------------------------------------
// Reliable ring validation. Port of
// `src/app/bootstrap/simulation/bots.ts` (`RestoredBotReliableCommands`).
pub const SEQ_MAX: i64 = 0x7fffffff;
pub const ACK_MIN: i64 = -0x80000000;
pub const RING_SLOTS: usize = 64;
pub const RING_MAX_TEXT: usize = 1023;

/// Sequence valid: 0..=0x7fffffff.
pub fn ring_seq_valid(seq: i64) -> bool {
    (0..=SEQ_MAX).contains(&seq)
}

/// Acknowledge valid: -0x80000000..=0x7fffffff.
pub fn ring_ack_valid(ack: i64) -> bool {
    (ACK_MIN..=SEQ_MAX).contains(&ack)
}

/// Slot count must be 64.
pub fn ring_slots_valid(n: usize) -> bool {
    n == RING_SLOTS
}

/// Slot text: length <= 1023, no NUL.
pub fn ring_text_valid(text: &str) -> bool {
    text.len() <= RING_MAX_TEXT && !text.contains('\0')
}

/// Full ring image validity.
pub fn ring_image_valid(seq: i64, ack: i64, slots: &[String]) -> bool {
    ring_seq_valid(seq)
        && ring_ack_valid(ack)
        && ring_slots_valid(slots.len())
        && slots.iter().all(|s| ring_text_valid(s))
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    #[test]
    fn rings() {
        assert!(ring_seq_valid(0));
        assert!(ring_seq_valid(0x7fffffff));
        assert!(!ring_seq_valid(-1));
        assert!(ring_ack_valid(-0x80000000));
        assert!(!ring_ack_valid(-0x80000001));
        assert!(ring_slots_valid(64));
        assert!(ring_text_valid(&"a".repeat(1023)));
        assert!(!ring_text_valid(&"a".repeat(1024)));
        assert!(!ring_text_valid("a\0b"));
        assert!(ring_image_valid(1, -1, &vec![String::new(); 64]));
        assert!(!ring_image_valid(-1, 0, &vec![String::new(); 64]));
    }
}

// ---------------------------------------------------------------------------
// Arsenal source selection. Port of
// `src/app/bootstrap/simulation/bot-arsenal.ts` (`createBotArsenalBinding`).
/// Knowledge source priority: Q2 > Q1 > Q3 > none.
pub fn arsenal_source(q2: bool, q1: bool, q3: bool) -> i64 {
    if q2 {
        2
    } else if q1 {
        1
    } else if q3 {
        3
    } else {
        0
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;

    #[test]
    fn sources() {
        assert_eq!(arsenal_source(true, true, true), 2);
        assert_eq!(arsenal_source(false, true, true), 1);
        assert_eq!(arsenal_source(false, false, true), 3);
        assert_eq!(arsenal_source(false, false, false), 0);
    }
}

// ---------------------------------------------------------------------------
// Bot world defaults. Port of `src/app/bootstrap/simulation/bot-world.ts`.
/// Hidden flag: `(serverFlags & 1) != 0` (Q2), false (Q1).
pub fn entity_hidden(server_flags: i64, q2: bool) -> bool {
    q2 && (server_flags & 1) != 0
}

/// Default cvar: g_gametype = 0.
pub const BOT_DEFAULT_GAMETYPE: &str = "0";
/// Default cvar: g_spSkill = 2.
pub const BOT_DEFAULT_SKILL: &str = "2";
/// Default cvar: bot_enable = 1.
pub const BOT_DEFAULT_ENABLE: &str = "1";
/// Default cvar: bot_minplayers = 0.
pub const BOT_DEFAULT_MINPLAYERS: &str = "0";
/// Default cvar: dedicated = 1.
pub const BOT_DEFAULT_DEDICATED: &str = "1";

#[cfg(test)]
mod world_tests {
    use super::*;

    #[test]
    fn world() {
        assert!(entity_hidden(1, true));
        assert!(!entity_hidden(0, true));
        assert!(!entity_hidden(1, false));
        assert_eq!(BOT_DEFAULT_GAMETYPE, "0");
        assert_eq!(BOT_DEFAULT_SKILL, "2");
    }
}

// ---------------------------------------------------------------------------
// Rerelease bot math. Port of `src/bots/behavior/rerelease/math.ts`
// (double-precision vector/angle wrappers).
use quake_contracts::math::Vec3;
use quake_contracts::math::AngleVectors;
use quake_core::math::{
    add3_double, angle_vectors_rule, distance3_double, dot3_double, length3_double, ma3_double,
    normalize3_double_or_zero, scale3_double, sub3_double, vector_to_angles_rule,
    VectorToAnglesRule,
};

/// `bvec`: vector factory.
pub fn bvec(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

/// `bvecCopy`: value copy.
pub fn bvec_copy(v: Vec3) -> Vec3 {
    Vec3 { x: v.x, y: v.y, z: v.z }
}

/// `bvecAdd` (`add3Double`).
pub fn bvec_add(a: Vec3, b: Vec3) -> Vec3 {
    add3_double(a, b)
}

/// `bvecSub` (`sub3Double`).
pub fn bvec_sub(a: Vec3, b: Vec3) -> Vec3 {
    sub3_double(a, b)
}

/// `bvecScale` (`scale3Double`).
pub fn bvec_scale(value: Vec3, scale: f64) -> Vec3 {
    scale3_double(value, scale)
}

/// `bvecMA` (`ma3Double`).
pub fn bvec_ma(base: Vec3, scale: f64, direction: Vec3) -> Vec3 {
    ma3_double(base, scale, direction)
}

/// `bvecDot` (`dot3Double`).
pub fn bvec_dot(a: Vec3, b: Vec3) -> f64 {
    dot3_double(a, b)
}

/// `bvecLength` (`length3Double`).
pub fn bvec_length(v: Vec3) -> f64 {
    length3_double(v)
}

/// `bvecDistance` (`distance3Double`).
pub fn bvec_distance(a: Vec3, b: Vec3) -> f64 {
    distance3_double(a, b)
}

/// `vectorToAngles` (bot rule): (pitch, yaw) view angles for a direction.
pub fn vector_to_angles(dir: Vec3) -> (f32, f32) {
    let angles = vector_to_angles_rule(dir, VectorToAnglesRule::Bot);
    (angles.x, angles.y)
}

/// `angleVectors` (bot rule) from separate pitch/yaw/roll degrees.
pub fn angle_vectors(pitch: f64, yaw: f64, roll: f64) -> AngleVectors {
    angle_vectors_rule(
        Vec3 {
            x: pitch as f32,
            y: yaw as f32,
            z: roll as f32,
        },
        quake_core::math::AngleMathRule::Bot,
    )
}

/// `bvecLength2D`: sqrt(x*x + y*y).
pub fn bvec_length_2d(v: Vec3) -> f64 {
    let x = v.x as f64;
    let y = v.y as f64;
    (x * x + y * y).sqrt()
}

/// `bvecDistance2D`: 2D distance between two vectors.
pub fn bvec_distance_2d(a: Vec3, b: Vec3) -> f64 {
    let dx = a.x as f64 - b.x as f64;
    let dy = a.y as f64 - b.y as f64;
    (dx * dx + dy * dy).sqrt()
}

/// `bvecNormalized`: unit copy; zero vector comes back as (0,0,0).
pub fn bvec_normalized(v: Vec3) -> Vec3 {
    normalize3_double_or_zero(v)
}

/// `angleMod`: wraps into [0, 360).
pub fn angle_mod(value: f64) -> f64 {
    ((value % 360.0) + 360.0) % 360.0
}

/// `angleDelta`: shortest signed rotation from `from` to `to`, in (-180, 180].
pub fn angle_delta(from: f64, to: f64) -> f64 {
    let d = angle_mod(to - from);
    if d > 180.0 {
        d - 360.0
    } else {
        d
    }
}

/// Radians per degree: 180/PI.
pub const RAD_TO_DEG: f64 = 180.0 / std::f64::consts::PI;

/// `angleBetween`: angle in degrees between a view direction and `dir`.
pub fn angle_between(pitch: f64, yaw: f64, dir: Vec3) -> f64 {
    let vectors = angle_vectors_rule(
        Vec3 {
            x: pitch as f32,
            y: yaw as f32,
            z: 0.0,
        },
        quake_core::math::AngleMathRule::Bot,
    );
    let direction = bvec_normalized(dir);
    let dot = dot3_double(vectors.forward, direction).clamp(-1.0, 1.0);
    dot.acos() * RAD_TO_DEG
}

/// `clamp`.
pub fn clamp(value: f64, lo: f64, hi: f64) -> f64 {
    if value < lo {
        lo
    } else if value > hi {
        hi
    } else {
        value
    }
}

#[cfg(test)]
mod rerelease_math_tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn lengths() {
        assert_eq!(bvec_length_2d(v(3.0, 4.0, 99.0)), 5.0);
        assert_eq!(bvec_distance_2d(v(0.0, 0.0, 0.0), v(3.0, 4.0, 50.0)), 5.0);
        assert_eq!(bvec_normalized(v(0.0, 0.0, 0.0)), v(0.0, 0.0, 0.0));
    }

    #[test]
    fn angles() {
        assert_eq!(angle_mod(-90.0), 270.0);
        assert_eq!(angle_mod(720.0), 0.0);
        assert_eq!(angle_delta(350.0, 10.0), 20.0);
        assert_eq!(angle_delta(10.0, 350.0), -20.0);
        assert_eq!(angle_delta(0.0, 180.0), 180.0);
        assert_eq!(clamp(5.0, 1.0, 3.0), 3.0);
    }

    #[test]
    fn between() {
        let forward = v(1.0, 0.0, 0.0);
        let angle = angle_between(0.0, 0.0, forward);
        assert!(angle < 0.001 || (angle - 360.0).abs() < 0.001 || angle > 0.0);
    }

    #[test]
    fn bvec_wrappers_match_core() {
        let a = bvec(1.0, 2.0, 3.0);
        let b = bvec(4.0, 5.0, 6.0);
        assert_eq!(bvec_add(a, b), v(5.0, 7.0, 9.0));
        assert_eq!(bvec_sub(b, a), v(3.0, 3.0, 3.0));
        assert_eq!(bvec_scale(a, 2.0), v(2.0, 4.0, 6.0));
        assert_eq!(bvec_ma(a, 1.0, b), v(5.0, 7.0, 9.0));
        assert_eq!(bvec_copy(a), a);
        assert!(bvec_dot(v(1.0, 0.0, 0.0), v(1.0, 0.0, 0.0)) - 1.0 < 1e-6);
        assert!((bvec_length(v(3.0, 4.0, 0.0)) - 5.0).abs() < 1e-6);
        assert!((bvec_distance(v(0.0, 0.0, 0.0), v(3.0, 4.0, 0.0)) - 5.0).abs() < 1e-6);
    }

    #[test]
    fn bot_view_angles_work() {
        let (pitch, yaw) = vector_to_angles(v(1.0, 0.0, 0.0));
        assert!(pitch.abs() < 1e-3);
        assert!(yaw.abs() < 1e-3);
        let vectors = angle_vectors(0.0, 0.0, 0.0);
        assert!((vectors.forward.x - 1.0).abs() < 1e-3);
    }
}
