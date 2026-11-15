// SPDX-License-Identifier: GPL-2.0-or-later
//! Order target helpers. Port of `bots/behavior/q3/ai-orders.ts`
//! (identity/team helpers, carriers, remembered tasks, CTF /
//! 1FCTF / obelisk / harvester seek+retreat goals, team goals).

use quake_contracts::math::Vec3;

use crate::behavior::q3::ai_chat::MAX_CLIENTS;

pub const ORDER_REJECTED: i32 = -1;

#[derive(Clone, Debug, PartialEq)]
pub struct BotOrderTargetNode {
    pub name: String,
    pub order: i32,
    pub origin: Option<Vec3>,
    pub group: Option<usize>,
    pub slot: Option<usize>,
    pub waypoint: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BotOrderTargetKind {
    Assigned { name: String, order: i32 },
    Here { order: i32 },
    Position { order: i32, origin: Vec3 },
    CampPosition { order: i32, origin: Vec3 },
    CampWaypoint { order: i32, waypoint: usize },
}

pub fn bot_clean_string(text: &str) -> String {
    let bytes: Vec<u8> = text.bytes().collect();
    let mut output = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let code = bytes[i];
        if code == 0 {
            break;
        }
        if code == 94 && i + 1 < bytes.len() && bytes[i + 1] != 94 && bytes[i + 1] != 0 {
            i += 2;
            continue;
        }
        if (32..=126).contains(&code) {
            output.push(code as char);
        }
        i += 1;
    }
    output
}

pub fn stristr(text: &str, part: &str) -> Option<String> {
    let fold = |value: &str| -> String {
        value
            .bytes()
            .map(|c| if c.is_ascii_lowercase() { c - 32 } else { c })
            .collect::<Vec<u8>>()
            .into_iter()
            .map(|c| c as char)
            .collect()
    };
    let input: &str = match text.find('\0') {
        Some(idx) => &text[..idx],
        None => text,
    };
    let pattern: &str = match part.find('\0') {
        Some(idx) => &part[..idx],
        None => part,
    };
    let offset = fold(input).find(&fold(pattern))?;
    if offset >= input.len() {
        None
    } else {
        Some(input[offset..].to_string())
    }
}

pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

pub fn team_play_is_on(gametype: i32) -> bool {
    gametype >= GT_TEAM
}

pub fn bot_opposite_team(team: i32) -> i32 {
    match team {
        TEAM_RED => TEAM_BLUE,
        TEAM_BLUE => TEAM_RED,
        _ => TEAM_FREE,
    }
}

pub(crate) fn info_value_for_key(input: &str, wanted: &str) -> String {
    let bytes: Vec<u8> = input.bytes().collect();
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let text = &bytes[..end];
    let key_end = wanted.bytes().position(|b| b == 0).unwrap_or(wanted.len());
    let key: Vec<u8> = wanted.bytes().take(key_end).collect();
    let fold = |value: &[u8]| -> Vec<u8> {
        value
            .iter()
            .map(|&b| if (65..=90).contains(&b) { b + 32 } else { b })
            .collect()
    };
    let folded_key = fold(&key);
    let mut cursor = if !text.is_empty() && text[0] == b'\\' {
        1
    } else {
        0
    };
    while cursor < text.len() {
        let Some(sep_off) = text[cursor..].iter().position(|&b| b == b'\\') else {
            return String::new();
        };
        let separator = cursor + sep_off;
        let after = &text[separator + 1..];
        let (value_end, value) = match after.iter().position(|&b| b == b'\\') {
            Some(off) => (separator + 1 + off, &after[..off]),
            None => (text.len(), after),
        };
        if fold(&text[cursor..separator]) == folded_key {
            return value.iter().map(|&b| b as char).collect();
        }
        cursor = value_end + 1;
    }
    String::new()
}

pub(crate) fn game_atoi(text: &str) -> i32 {
    let bytes: Vec<u8> = text.bytes().collect();
    let mut offset = 0usize;
    let byte = |offset: usize| -> i32 {
        if offset >= bytes.len() {
            0
        } else {
            bytes[offset] as i32
        }
    };
    while byte(offset) <= 32 && byte(offset) != 0 {
        offset += 1;
    }
    if byte(offset) == 0 {
        return 0;
    }
    let mut sign = 1i32;
    if byte(offset) == 43 || byte(offset) == 45 {
        if byte(offset) == 45 {
            sign = -1;
        }
        offset += 1;
    }
    let mut value: i32 = 0;
    loop {
        let character = byte(offset);
        offset += 1;
        if !(48..=57).contains(&character) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(character - 48);
    }
    value.wrapping_mul(sign)
}

pub fn team_from_config(client: i32, configstring: &str) -> i32 {
    if !(0..128).contains(&client) {
        return TEAM_FREE;
    }
    let truncated: String = configstring.chars().take(1023).collect();
    let team = game_atoi(&info_value_for_key(&truncated, "t"));
    match team {
        TEAM_RED => TEAM_RED,
        TEAM_BLUE => TEAM_BLUE,
        _ => TEAM_FREE,
    }
}

pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;

pub fn bot_ctf_carrying_flag(gametype: i32, red_flag: i32, blue_flag: i32) -> i32 {
    if gametype != GT_CTF {
        return 0;
    }
    if red_flag > 0 {
        return 1;
    }
    if blue_flag > 0 {
        return 2;
    }
    0
}

pub fn bot_1fctf_carrying_flag(gametype: i32, neutral_flag: i32) -> bool {
    gametype == GT_1FCTF && neutral_flag > 0
}

pub fn bot_harvester_carrying_cubes(gametype: i32, red_cube: i32, blue_cube: i32) -> bool {
    gametype == GT_HARVESTER && (red_cube > 0 || blue_cube > 0)
}

pub fn bot_synonym_context(gametype: i32, missionpack: bool, team_red: bool) -> i32 {
    let mut result = 1 | 2 | 1024;
    if gametype == GT_CTF || (missionpack && gametype == GT_1FCTF) {
        result |= if team_red { 4 } else { 8 };
    } else if missionpack && gametype == GT_OBELISK {
        result |= if team_red { 32 } else { 64 };
    } else if missionpack && gametype == GT_HARVESTER {
        result |= if team_red { 128 } else { 256 };
    }
    result
}

pub fn bot_same_team(
    client: i32,
    client_config: &str,
    entity: i32,
    entity_config: &str,
    gametype: i32,
) -> bool {
    if !(0..128).contains(&client) || !(0..128).contains(&entity) || !team_play_is_on(gametype) {
        return false;
    }
    let a = game_atoi(&info_value_for_key(
        &client_config.chars().take(1023).collect::<String>(),
        "t",
    ));
    let b = game_atoi(&info_value_for_key(
        &entity_config.chars().take(1023).collect::<String>(),
        "t",
    ));
    a == b
}

pub fn kin_target_kind(target: &BotOrderTargetNode) -> BotOrderTargetKind {
    if let Some(origin) = target.origin {
        return BotOrderTargetKind::Position {
            order: target.order,
            origin,
        };
    }
    if let Some(wp) = target.waypoint {
        return BotOrderTargetKind::CampWaypoint {
            order: target.order,
            waypoint: wp,
        };
    }
    BotOrderTargetKind::Assigned {
        name: target.name.clone(),
        order: target.order,
    }
}

#[cfg(test)]
mod tests;

/// `clientName` (ai-orders.ts): clean name from the configstring,
/// `size - 1` cap, out-of-range placeholder.
pub fn client_name(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    size: usize,
) -> String {
    if !(0..MAX_CLIENTS).contains(&client) {
        return "[client out of range]".to_string();
    }
    let info = context.client_info(client);
    let name = info_value_for_key(&info, "n");
    let size = if size == 0 { 36 } else { size };
    bot_clean_string(
        &name
            .chars()
            .take(size.saturating_sub(1))
            .collect::<String>(),
    )
}

/// `clientFromName`: first client whose name matches (case-insensitive).
pub fn client_from_name(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    name: &str,
) -> i32 {
    if context.team.client_from_name_max_clients == 0 {
        context.team.client_from_name_max_clients = context.sv_maxclients();
    }
    let maximum = context.team.client_from_name_max_clients.min(MAX_CLIENTS);
    let wanted = name.to_lowercase();
    for client in 0..maximum {
        let info = context.client_info(client);
        if info_value_for_key(&bot_clean_string(&info), "n").to_lowercase() == wanted {
            return client;
        }
    }
    -1
}

/// `botTeam`: the state's team from its configstring.
pub fn bot_team(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    if context.game_type() < GT_TEAM {
        return TEAM_FREE;
    }
    team_from_config(state.client, &context.client_info(state.client))
}

/// `botSameTeam` (context form).
pub fn bot_same_team_context(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    entity: i32,
) -> bool {
    if !(0..MAX_CLIENTS).contains(&state.client)
        || !(0..MAX_CLIENTS).contains(&entity)
        || context.game_type() < GT_TEAM
    {
        return false;
    }
    game_atoi(&info_value_for_key(&context.client_info(state.client), "t"))
        == game_atoi(&info_value_for_key(&context.client_info(entity), "t"))
}

/// `easyClientName`: stripped lowercase name for chat variables.
pub fn easy_client_name(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    size: usize,
) -> String {
    let size = if size == 0 { 36 } else { size };
    let mut name: String = client_name(context, client, 128)
        .chars()
        .map(|c| {
            let code = c as u32 & 127;
            char::from_u32(code).unwrap_or('\0')
        })
        .filter(|c| *c != '\0')
        .collect::<String>()
        .replace(' ', "");
    let left = name.find('[');
    let right = name.find(']');
    if let (Some(l), Some(r)) = (left, right) {
        name = format!("{}{}", &name[..l.min(r)], &name[r.max(l) + 1..]);
    }
    if name.to_lowercase().starts_with("mr") {
        name = name[2..].to_string();
    }
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(size.saturating_sub(1))
        .collect()
}

/// `botRememberLastOrderedTask`: snapshot the current order.
pub fn bot_remember_last_ordered_task(
    _context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    if !state.ordered {
        return;
    }
    state.last_goal_decisionmaker = state.decisionmaker;
    state.last_goal_ltg_type = state.ltg_type;
    state.last_goal_team_goal = state.team_goal;
    state.last_goal_teammate = state.teammate;
}

/// `botSetLastOrderedTask`: restore the remembered order (pure
/// form, no nav host). The full TS form also publishes the
/// `teamtask` userinfo and picks an alternate route; see
/// [`bot_set_last_ordered_task_with_nav`].
pub fn bot_set_last_ordered_task(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    if context.game_type() == GT_CTF
        && state.last_goal_ltg_type == BotLongTermGoal::RETURNFLAG as i32
    {
        let own = if bot_team(context, state) == TEAM_RED {
            state.red_flag_status
        } else {
            state.blue_flag_status
        };
        if own == 0 {
            state.last_goal_ltg_type = 0;
        }
    }
    if state.last_goal_ltg_type == 0 {
        return false;
    }
    state.decisionmaker = state.last_goal_decisionmaker;
    state.ordered = true;
    state.ltg_type = state.last_goal_ltg_type;
    state.team_goal = state.last_goal_team_goal;
    state.teammate = state.last_goal_teammate;
    state.team_goal_time = context.time + 300.0;
    true
}

/// `botSetLastOrderedTask` full: pure restore plus the
/// `teamtask` userinfo publish and, for CTF GETFLAG, the
/// alternate-route pick when the enemy base is farther than
/// the own base (TS `botSetLastOrderedTask`).
pub fn bot_set_last_ordered_task_with_nav<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    if context.game_type() == GT_CTF
        && state.last_goal_ltg_type == BotLongTermGoal::RETURNFLAG as i32
    {
        let own = if bot_team(context, state) == TEAM_RED {
            state.red_flag_status
        } else {
            state.blue_flag_status
        };
        if own == 0 {
            state.last_goal_ltg_type = 0;
        }
    }
    if state.last_goal_ltg_type == 0 {
        return false;
    }
    state.decisionmaker = state.last_goal_decisionmaker;
    state.ordered = true;
    state.ltg_type = state.last_goal_ltg_type;
    state.team_goal = state.last_goal_team_goal;
    state.teammate = state.last_goal_teammate;
    state.team_goal_time = context.time + 300.0;
    bot_set_team_status(context, state);
    if context.game_type() == GT_CTF && state.ltg_type == BotLongTermGoal::GETFLAG as i32 {
        let team_area = bot_team_flag(context, state).area;
        let enemy_area = bot_enemy_flag(context, state).area;
        let team_time = host.travel_time(
            state,
            team_area,
            crate::behavior::q3::ai_navigation::TRAVEL_FLAGS_DEFAULT,
        );
        let enemy_time = host.travel_time(
            state,
            enemy_area,
            crate::behavior::q3::ai_navigation::TRAVEL_FLAGS_DEFAULT,
        );
        if enemy_time > team_time {
            let base = bot_opposite_team_context(context, state);
            crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(context, state, base);
        }
    }
    true
}

/// `botOppositeTeam` (context form).
pub fn bot_opposite_team_context(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    bot_opposite_team(bot_team(context, state))
}

/// `rawClientName` (null when the configstring is missing).
pub fn raw_client_name(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
) -> Option<String> {
    if !(0..MAX_CLIENTS).contains(&client) {
        return None;
    }
    let info = context
        .configstrings
        .get(&(crate::behavior::q3::ai_team::CS_PLAYERS as usize + client as usize))?;
    let truncated: String = info.chars().take(1023).collect();
    Some(info_value_for_key(&truncated, "n"))
}

/// `copyClientNameToTeamLeader`.
pub fn copy_client_name_to_team_leader(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    if let Some(name) = raw_client_name(context, client) {
        state.copy_team_leader_client_name(&name);
    }
}

/// `clientSkin`: the "model" userinfo value.
pub fn client_skin(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    size: usize,
) -> String {
    if !(0..MAX_CLIENTS).contains(&client) {
        return "[client out of range]".to_string();
    }
    let size = if size == 0 { 128 } else { size };
    info_value_for_key(&context.client_info(client), "model")
        .chars()
        .take(size.saturating_sub(1))
        .collect()
}

/// `clientOnSameTeamFromName`.
pub fn client_on_same_team_from_name(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    name: &str,
) -> i32 {
    if context.team.client_on_same_team_from_name_max_clients == 0 {
        context.team.client_on_same_team_from_name_max_clients = context.sv_maxclients();
    }
    let maximum = context
        .team
        .client_on_same_team_from_name_max_clients
        .min(MAX_CLIENTS);
    let wanted = name.to_lowercase();
    for i in 0..maximum {
        if !bot_same_team_context(context, state, i) {
            continue;
        }
        let info = bot_clean_string(&context.client_info(i));
        if info_value_for_key(&info, "n").to_lowercase() == wanted {
            return i;
        }
    }
    -1
}

/// `botEnemyFlag`: the opponent's flag goal.
pub fn bot_enemy_flag(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> crate::behavior::q3::ai_state::BotGoalState {
    if bot_team(context, state) == TEAM_RED {
        context.deathmatch.ctf_blue_flag
    } else {
        context.deathmatch.ctf_red_flag
    }
}

/// `botTeamFlag`: this team's flag goal.
pub fn bot_team_flag(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> crate::behavior::q3::ai_state::BotGoalState {
    if bot_team(context, state) == TEAM_RED {
        context.deathmatch.ctf_red_flag
    } else {
        context.deathmatch.ctf_blue_flag
    }
}

fn inventory(state: &crate::behavior::q3::ai_state::BotState, slot: i32) -> i32 {
    state.inventory.get(slot as usize).copied().unwrap_or(0)
}

/// `botCTFCarryingFlag`.
pub fn bot_ctf_carrying_flag_context(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> crate::behavior::q3::ai_definitions::BotCtfFlag {
    use crate::behavior::q3::ai_definitions::{BotCtfFlag, BotInventory};
    match bot_ctf_carrying_flag(
        context.game_type(),
        inventory(state, BotInventory::REDFLAG as i32),
        inventory(state, BotInventory::BLUEFLAG as i32),
    ) {
        1 => BotCtfFlag::RED,
        2 => BotCtfFlag::BLUE,
        _ => BotCtfFlag::NONE,
    }
}

/// `bot1FCTFCarryingFlag`.
pub fn bot_1fctf_carrying_flag_context(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    bot_1fctf_carrying_flag(
        context.game_type(),
        inventory(
            state,
            crate::behavior::q3::ai_definitions::BotInventory::NEUTRALFLAG as i32,
        ),
    )
}

/// `botHarvesterCarryingCubes` (context form).
pub fn bot_harvester_carrying_cubes_context(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    bot_harvester_carrying_cubes(
        context.game_type(),
        inventory(
            state,
            crate::behavior::q3::ai_definitions::BotInventory::REDCUBE as i32,
        ),
        inventory(
            state,
            crate::behavior::q3::ai_definitions::BotInventory::BLUECUBE as i32,
        ),
    )
}

/// `findClientByName`: first matching client (case-fold name match).
pub fn find_client_by_name(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    name: &str,
) -> i32 {
    let wanted = name.to_ascii_lowercase();
    for i in 0..MAX_CLIENTS {
        if !crate::behavior::q3::ai_chat::active_player(context, i) {
            continue;
        }
        let info = bot_clean_string(&context.client_info(i));
        if info_value_for_key(&info, "n").to_ascii_lowercase() == wanted {
            return i;
        }
    }
    -1
}

/// `findEnemyByName`: first matching enemy on the same team as state.
pub fn find_enemy_by_name(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    name: &str,
) -> i32 {
    let wanted = name.to_ascii_lowercase();
    for i in 0..MAX_CLIENTS {
        if !crate::behavior::q3::ai_chat::active_player(context, i) {
            continue;
        }
        if !bot_same_team_context(context, state, i) {
            continue;
        }
        let info = bot_clean_string(&context.client_info(i));
        if info_value_for_key(&info, "n").to_ascii_lowercase() == wanted {
            return i;
        }
    }
    -1
}

/// `teamPlayIsOn` (context form).
pub fn team_play_is_on_context(context: &crate::behavior::q3::ai_context::GameAiContext) -> bool {
    team_play_is_on(context.game_type())
}

/// `botRefuseOrder`: NEGATIVE ack + "no" voice when refusing
/// a recent order.
pub fn bot_refuse_order(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    if !state.ordered {
        return;
    }
    if state.order_time != 0.0 && state.order_time > (context.time - 10.0) as f32 as f64 {
        context.library.actions.action(
            state.client as usize,
            crate::behavior::library::actions::flags::NEGATIVE,
        );
        crate::behavior::q3::ai_team::bot_voice_chat(context, state, state.decisionmaker, "no");
        state.order_time = 0.0;
    }
}

/// `botSetUserInfo`: set the `teamtask` userinfo key. The RS
/// brain keeps userinfo in `configstrings` (TS reads/writes the
/// engine userinfo); `clientUserinfoChanged` is an engine hook
/// with no brain-side effect here.
pub fn bot_set_user_info(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    key: &str,
    value: &str,
) {
    let info = context
        .client_info(state.client)
        .chars()
        .take(1023)
        .collect::<String>();
    let mut prints: Vec<String> = Vec::new();
    let rewritten =
        crate::behavior::q3::catalog::info_set_value_for_key(&info, key, value, &mut prints);
    for line in prints {
        context.library.engine_print(&line);
    }
    if state.client >= 0 {
        context.configstrings.insert(
            crate::behavior::q3::ai_team::CS_PLAYERS as usize + state.client as usize,
            rewritten,
        );
    }
}

/// `botSetTeamStatus`: map the long-term goal to a `teamtask`
/// userinfo value (missionpack only).
pub fn bot_set_team_status(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    if state.product != "missionpack" {
        return;
    }
    let gametype = context.game_type();
    let mut task = 3;
    match state.ltg_type {
        x if x == BotLongTermGoal::TEAMACCOMPANY as i32 => {
            let info = context.observations.info(state.teammate);
            let missionpack = true;
            let carrying = ((gametype == GT_CTF || gametype == GT_1FCTF)
                && crate::behavior::q3::ai_combat::entity_carries_flag(&info, missionpack))
                || (gametype == GT_HARVESTER
                    && crate::behavior::q3::ai_combat::entity_carries_cubes(context, &info));
            task = if carrying { 6 } else { 4 };
        }
        x if x == BotLongTermGoal::DEFENDKEYAREA as i32
            || x == BotLongTermGoal::RUSHBASE as i32 =>
        {
            task = 2;
        }
        x if x == BotLongTermGoal::GETFLAG as i32
            || x == BotLongTermGoal::HARVEST as i32
            || x == BotLongTermGoal::ATTACKENEMYBASE as i32 =>
        {
            task = 1;
        }
        x if x == BotLongTermGoal::RETURNFLAG as i32 => {
            task = 5;
        }
        x if x == BotLongTermGoal::CAMP as i32 || x == BotLongTermGoal::CAMPORDER as i32 => {
            task = 7;
        }
        _ => {}
    }
    bot_set_user_info(context, state, "teamtask", &task.to_string());
}

/// `carrier`: first flag/cube carrier matching the team/visible
/// filters (`cubes` selects the cube carrier rule).
fn carrier<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    teammate: bool,
    visible: bool,
    cubes: bool,
) -> i32 {
    let maximum = std::cmp::min(context.max_clients(), MAX_CLIENTS);
    for i in 0..maximum {
        if i == state.client {
            continue;
        }
        let info = context.observations.info(i);
        if !info.valid {
            continue;
        }
        let carries = if cubes {
            crate::behavior::q3::ai_combat::entity_carries_cubes(context, &info)
        } else {
            crate::behavior::q3::ai_combat::entity_carries_flag(
                &info,
                state.product == "missionpack",
            )
        };
        if !carries {
            continue;
        }
        if bot_same_team_context(context, state, i) != teammate {
            continue;
        }
        if visible
            && crate::behavior::q3::ai_combat::bot_entity_visible(
                host,
                state.entity_num,
                state.eye,
                state.viewangles,
                360.0,
                i,
            ) <= 0.0
        {
            continue;
        }
        return i;
    }
    -1
}

/// `botTeamFlagCarrierVisible`.
pub fn bot_team_flag_carrier_visible<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    carrier(host, context, state, true, true, false)
}

/// `botTeamFlagCarrier` (no visibility requirement).
pub fn bot_team_flag_carrier(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    let maximum = std::cmp::min(context.max_clients(), MAX_CLIENTS);
    for i in 0..maximum {
        if i == state.client {
            continue;
        }
        let info = context.observations.info(i);
        if !info.valid {
            continue;
        }
        if !crate::behavior::q3::ai_combat::entity_carries_flag(
            &info,
            state.product == "missionpack",
        ) {
            continue;
        }
        if !bot_same_team_context(context, state, i) {
            continue;
        }
        return i;
    }
    -1
}

/// `botEnemyFlagCarrierVisible`.
pub fn bot_enemy_flag_carrier_visible<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    carrier(host, context, state, false, true, false)
}

/// `botTeamCubeCarrierVisible`.
pub fn bot_team_cube_carrier_visible<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    carrier(host, context, state, true, true, true)
}

/// `botEnemyCubeCarrierVisible`.
pub fn bot_enemy_cube_carrier_visible<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    carrier(host, context, state, false, true, true)
}

/// `botVisibleTeamMatesAndEnemies`: count visible flag carriers
/// by team within range.
pub fn bot_visible_team_mates_and_enemies<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    range: f64,
) -> (i32, i32) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let mut teammates = 0;
    let mut enemies = 0;
    let maximum = std::cmp::min(context.max_clients(), MAX_CLIENTS);
    for i in 0..maximum {
        if i == state.client {
            continue;
        }
        let info = context.observations.info(i);
        if !info.valid {
            continue;
        }
        if !crate::behavior::q3::ai_combat::entity_carries_flag(
            &info,
            state.product == "missionpack",
        ) {
            continue;
        }
        let direction = quake_core::math::sub3(info.origin, state.origin);
        if f(quake_core::math::dot3(direction, direction) as f64) > f(range * range) {
            continue;
        }
        if crate::behavior::q3::ai_combat::bot_entity_visible(
            host,
            state.entity_num,
            state.eye,
            state.viewangles,
            360.0,
            i,
        ) <= 0.0
        {
            continue;
        }
        if bot_same_team_context(context, state, i) {
            teammates += 1;
        } else {
            enemies += 1;
        }
    }
    (teammates, enemies)
}

/// `decideForSelf`.
fn decide_for_self(state: &mut crate::behavior::q3::ai_state::BotState) {
    state.decisionmaker = state.client;
    state.ordered = false;
}

/// `ownDecisionDeadline`.
fn own_decision_deadline(time: f64) -> i32 {
    let deadline = (time + 5.0) as f32 as f64;
    if !deadline.is_finite() || deadline < -2147483648.0 || deadline > 2147483647.0 {
        panic!("Bot own-decision deadline has undefined source float-to-int conversion");
    }
    deadline.trunc() as i32
}

/// `accompany`.
fn accompany(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    teammate: i32,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_ACCOMPANY_TIME};
    decide_for_self(state);
    state.teammate = teammate;
    state.teammate_visible_time = context.time;
    state.team_message_time = 0.0;
    state.arrive_time = 1.0;
    crate::behavior::q3::ai_team::bot_voice_chat(context, state, teammate, "onfollow");
    state.team_goal_time = (context.time + TEAM_ACCOMPANY_TIME as f64) as f32 as f64;
    state.ltg_type = BotLongTermGoal::TEAMACCOMPANY as i32;
    state.formation_dist = 3.5 * 32.0;
    bot_set_team_status(context, state);
}

/// `rushBase`.
fn rush_base(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, CTF_RUSHBASE_TIME};
    bot_refuse_order(context, state);
    state.ltg_type = BotLongTermGoal::RUSHBASE as i32;
    state.team_goal_time = (context.time + CTF_RUSHBASE_TIME as f64) as f32 as f64;
    state.rush_base_away_time = 0.0;
    decide_for_self(state);
}

/// `protectOrderedGoal`.
fn protect_ordered_goal(type_: i32) -> bool {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    type_ == BotLongTermGoal::TEAMHELP as i32
        || type_ == BotLongTermGoal::TEAMACCOMPANY as i32
        || type_ == BotLongTermGoal::CAMPORDER as i32
        || type_ == BotLongTermGoal::PATROL as i32
        || type_ == BotLongTermGoal::GETITEM as i32
}

/// `ctfGoal`.
fn ctf_goal(type_: i32, one_flag: bool) -> bool {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    protect_ordered_goal(type_)
        || type_ == BotLongTermGoal::DEFENDKEYAREA as i32
        || type_ == BotLongTermGoal::GETFLAG as i32
        || type_ == BotLongTermGoal::RUSHBASE as i32
        || type_ == BotLongTermGoal::RETURNFLAG as i32
        || type_ == BotLongTermGoal::MAKELOVE_UNDER as i32
        || type_ == BotLongTermGoal::MAKELOVE_ONTOP as i32
        || (one_flag && type_ == BotLongTermGoal::ATTACKENEMYBASE as i32)
}

/// `thresholds`.
fn thresholds(state: &crate::behavior::q3::ai_state::BotState) -> (f64, f64) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if (state.team_task_preference
        & (crate::behavior::q3::ai_definitions::BotTeamTaskPreference::ATTACKER as i32
            | crate::behavior::q3::ai_definitions::BotTeamTaskPreference::DEFENDER as i32))
        != 0
    {
        return (
            if (state.team_task_preference
                & crate::behavior::q3::ai_definitions::BotTeamTaskPreference::ATTACKER as i32)
                != 0
            {
                f(0.7)
            } else {
                f(0.2)
            },
            f(0.9),
        );
    }
    (f(0.4), f(0.7))
}

/// `defend`.
fn defend(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    goal: &crate::behavior::q3::ai_state::BotGoalState,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_DEFENDKEYAREA_TIME};
    decide_for_self(state);
    state.team_goal.copy_from(goal);
    state.ltg_type = BotLongTermGoal::DEFENDKEYAREA as i32;
    state.team_goal_time = (context.time + TEAM_DEFENDKEYAREA_TIME as f64) as f32 as f64;
    state.defend_away_time = 0.0;
    bot_set_team_status(context, state);
}

/// `roam`.
fn roam(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::CTF_ROAM_TIME;
    state.ltg_type = 0;
    state.ctf_roam_time = (context.time + CTF_ROAM_TIME as f64) as f32 as f64;
    bot_set_team_status(context, state);
}

/// `is_team_leader`: botTeamLeader over the brain state store.
fn is_team_leader(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    let leader_name = state.team_leader.clone();
    let client = client_from_name(context, &leader_name);
    if client < 0 {
        return false;
    }
    match context.states.get(client as usize) {
        Some(leader) => leader.inuse,
        None => false,
    }
}

/// `botCTFSeekGoals`.
pub fn bot_ctf_seek_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{
        BotCtfFlag, BotLongTermGoal, CTF_GETFLAG_TIME, CTF_RETURNFLAG_TIME,
    };
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let red_origin = context.deathmatch.ctf_red_flag.origin;
    let blue_origin = context.deathmatch.ctf_blue_flag.origin;
    let red_area = context.deathmatch.ctf_red_flag.area;
    let blue_area = context.deathmatch.ctf_blue_flag.area;
    let state_origin = state.origin;
    let team = bot_team(context, state);
    if bot_ctf_carrying_flag_context(context, state) != BotCtfFlag::NONE {
        if state.ltg_type != BotLongTermGoal::RUSHBASE as i32 {
            rush_base(context, state);
            let direction = if team == TEAM_RED {
                quake_core::math::sub3(state_origin, blue_origin)
            } else if team == TEAM_BLUE {
                quake_core::math::sub3(state_origin, red_origin)
            } else {
                quake_contracts::math::Vec3 {
                    x: 999.0,
                    y: 999.0,
                    z: 999.0,
                }
            };
            if (quake_core::math::length3(direction) as f64) < 128.0 {
                let base = bot_opposite_team_context(context, state);
                crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(
                    context, state, base,
                );
            } else {
                state.alt_route_goal.area = 0;
            }
            bot_set_user_info(context, state, "teamtask", "1");
            crate::behavior::q3::ai_team::bot_voice_chat(context, state, -1, "ihaveflag");
        } else if state.rush_base_away_time > context.time
            && ((if team == TEAM_RED {
                state.red_flag_status
            } else {
                state.blue_flag_status
            }) == 0)
        {
            state.rush_base_away_time = 0.0;
        }
        return;
    }
    if state.ltg_type == BotLongTermGoal::TEAMACCOMPANY as i32
        && !state.ordered
        && !crate::behavior::q3::ai_combat::entity_carries_flag(
            &context.observations.info(state.teammate),
            state.product == "missionpack",
        )
    {
        state.ltg_type = 0;
    }
    let flag_status = if team == TEAM_RED {
        state.red_flag_status * 2 + state.blue_flag_status
    } else {
        state.blue_flag_status * 2 + state.red_flag_status
    };
    if flag_status == 1 {
        if (state.own_decision_time as f64) < context.time
            && !(state.ltg_type == BotLongTermGoal::DEFENDKEYAREA as i32
                && (state.team_goal.number == context.deathmatch.ctf_red_flag.number
                    || state.team_goal.number == context.deathmatch.ctf_blue_flag.number))
        {
            let teammate = bot_team_flag_carrier_visible(host, context, state);
            if teammate >= 0
                && (state.ltg_type != BotLongTermGoal::TEAMACCOMPANY as i32
                    || state.teammate != teammate)
            {
                bot_refuse_order(context, state);
                accompany(context, state, teammate);
                state.own_decision_time = own_decision_deadline(context.time);
            }
        }
        return;
    }
    if flag_status == 2 {
        if (state.own_decision_time as f64) < context.time {
            let _ = bot_enemy_flag_carrier_visible(host, context, state);
            if state.ltg_type != BotLongTermGoal::GETFLAG as i32
                && state.ltg_type != BotLongTermGoal::RETURNFLAG as i32
                && !protect_ordered_goal(state.ltg_type)
            {
                bot_refuse_order(context, state);
                decide_for_self(state);
                state.ltg_type = if context.random() < 0.5 {
                    BotLongTermGoal::GETFLAG as i32
                } else {
                    BotLongTermGoal::RETURNFLAG as i32
                };
                state.team_message_time = 0.0;
                state.team_goal_time = (context.time + CTF_GETFLAG_TIME as f64) as f32 as f64;
                let base = bot_opposite_team_context(context, state);
                crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(
                    context, state, base,
                );
                bot_set_team_status(context, state);
                state.own_decision_time = own_decision_deadline(context.time);
            }
        }
        return;
    }
    if flag_status == 3 {
        if (state.own_decision_time as f64) < context.time
            && state.ltg_type != BotLongTermGoal::RETURNFLAG as i32
            && state.ltg_type != BotLongTermGoal::TEAMACCOMPANY as i32
        {
            let teammate = bot_team_flag_carrier_visible(host, context, state);
            bot_refuse_order(context, state);
            if teammate >= 0 {
                accompany(context, state, teammate);
            } else {
                decide_for_self(state);
                state.team_message_time = (context.time + f(2.0 * context.random())) as f32 as f64;
                state.ltg_type = BotLongTermGoal::RETURNFLAG as i32;
                state.team_goal_time = (context.time + CTF_RETURNFLAG_TIME as f64) as f32 as f64;
                let base = bot_opposite_team_context(context, state);
                crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(
                    context, state, base,
                );
                bot_set_team_status(context, state);
            }
            state.own_decision_time = own_decision_deadline(context.time);
        }
        return;
    }
    if is_team_leader(context, state) {
        return;
    }
    if state.last_goal_ltg_type != 0 {
        state.team_goal_time = (state.team_goal_time + 60.0) as f32 as f64;
    }
    if !state.ordered && state.last_goal_ltg_type != 0 {
        state.ltg_type = 0;
    }
    if ctf_goal(state.ltg_type, false) || bot_set_last_ordered_task(context, state) {
        return;
    }
    if (state.own_decision_time as f64) > context.time
        || state.ctf_roam_time > context.time
        || host.aggression(state) < 50.0
    {
        return;
    }
    state.team_message_time = (context.time + f(2.0 * context.random())) as f32 as f64;
    let (attack, defense) = thresholds(state);
    let random = context.random();
    if random < attack && red_area != 0 && blue_area != 0 {
        decide_for_self(state);
        state.ltg_type = BotLongTermGoal::GETFLAG as i32;
        state.team_goal_time = (context.time + CTF_GETFLAG_TIME as f64) as f32 as f64;
        let base = bot_opposite_team_context(context, state);
        crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(context, state, base);
        bot_set_team_status(context, state);
    } else if random < defense && red_area != 0 && blue_area != 0 {
        let goal = bot_team_flag(context, state);
        defend(context, state, &goal);
    } else {
        roam(context, state);
    }
    state.own_decision_time = own_decision_deadline(context.time);
    if context.library.debug_build() {
        crate::behavior::q3::ai_command::bot_print_team_goal(context, state);
    }
}

/// `botCTFRetreatGoals`.
pub fn bot_ctf_retreat_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    _host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{BotCtfFlag, BotLongTermGoal};
    if bot_ctf_carrying_flag_context(context, state) != BotCtfFlag::NONE
        && state.ltg_type != BotLongTermGoal::RUSHBASE as i32
    {
        rush_base(context, state);
        bot_set_team_status(context, state);
    }
}

/// `bot1FCTFSeekGoals`.
pub fn bot_1fctf_seek_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{
        BotLongTermGoal, CTF_GETFLAG_TIME, TEAM_ATTACKENEMYBASE_TIME,
    };
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let neutral_area = context.deathmatch.ctf_neutral_flag.area;
    let red_area = context.deathmatch.ctf_red_flag.area;
    let blue_area = context.deathmatch.ctf_blue_flag.area;
    if bot_1fctf_carrying_flag_context(context, state) {
        if state.ltg_type != BotLongTermGoal::RUSHBASE as i32 {
            rush_base(context, state);
            let base = bot_opposite_team_context(context, state);
            crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(context, state, base);
            bot_set_team_status(context, state);
            crate::behavior::q3::ai_team::bot_voice_chat(context, state, -1, "ihaveflag");
        }
        return;
    }
    if state.ltg_type == BotLongTermGoal::TEAMACCOMPANY as i32
        && !state.ordered
        && !crate::behavior::q3::ai_combat::entity_carries_flag(
            &context.observations.info(state.teammate),
            state.product == "missionpack",
        )
    {
        state.ltg_type = 0;
    }
    if state.neutral_flag_status == 1 {
        if (state.own_decision_time as f64) < context.time {
            if state.ltg_type != BotLongTermGoal::TEAMACCOMPANY as i32 {
                let teammate = bot_team_flag_carrier_visible(host, context, state);
                if teammate >= 0 {
                    bot_refuse_order(context, state);
                    accompany(context, state, teammate);
                    state.own_decision_time = own_decision_deadline(context.time);
                    return;
                }
            }
            if ctf_goal(state.ltg_type, true)
                && state.ltg_type != BotLongTermGoal::RETURNFLAG as i32
            {
                return;
            }
            if state.ltg_type != BotLongTermGoal::ATTACKENEMYBASE as i32 {
                bot_refuse_order(context, state);
                decide_for_self(state);
                let goal = bot_enemy_flag(context, state);
                state.team_goal.copy_from(&goal);
                state.ltg_type = BotLongTermGoal::ATTACKENEMYBASE as i32;
                state.team_goal_time =
                    (context.time + TEAM_ATTACKENEMYBASE_TIME as f64) as f32 as f64;
                bot_set_team_status(context, state);
                state.own_decision_time = own_decision_deadline(context.time);
            }
        }
        return;
    }
    if state.neutral_flag_status == 2 {
        if (state.own_decision_time as f64) < context.time {
            let _ = bot_enemy_flag_carrier_visible(host, context, state);
            if protect_ordered_goal(state.ltg_type) {
                return;
            }
            if state.ltg_type != BotLongTermGoal::DEFENDKEYAREA as i32 {
                bot_refuse_order(context, state);
                let goal = bot_team_flag(context, state);
                defend(context, state, &goal);
                state.own_decision_time = own_decision_deadline(context.time);
            }
        }
        return;
    }
    if is_team_leader(context, state) {
        return;
    }
    if state.last_goal_ltg_type != 0 {
        state.team_goal_time = (state.team_goal_time + 60.0) as f32 as f64;
    }
    if !state.ordered && state.last_goal_ltg_type != 0 {
        state.ltg_type = 0;
    }
    if ctf_goal(state.ltg_type, true) || bot_set_last_ordered_task(context, state) {
        return;
    }
    if (state.own_decision_time as f64) > context.time
        || state.ctf_roam_time > context.time
        || host.aggression(state) < 50.0
    {
        return;
    }
    state.team_message_time = (context.time + f(2.0 * context.random())) as f32 as f64;
    let (attack, defense) = thresholds(state);
    let random = context.random();
    if random < attack && neutral_area != 0 {
        decide_for_self(state);
        state.ltg_type = BotLongTermGoal::GETFLAG as i32;
        state.team_goal_time = (context.time + CTF_GETFLAG_TIME as f64) as f32 as f64;
        bot_set_team_status(context, state);
    } else if random < defense && red_area != 0 && blue_area != 0 {
        let goal = bot_team_flag(context, state);
        defend(context, state, &goal);
    } else {
        roam(context, state);
    }
    state.own_decision_time = own_decision_deadline(context.time);
    if context.library.debug_build() {
        crate::behavior::q3::ai_command::bot_print_team_goal(context, state);
    }
}

/// `bot1FCTFRetreatGoals`.
pub fn bot_1fctf_retreat_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    _host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    if bot_1fctf_carrying_flag_context(context, state)
        && state.ltg_type != BotLongTermGoal::RUSHBASE as i32
    {
        rush_base(context, state);
        bot_set_team_status(context, state);
    }
}

/// `botObeliskSeekGoals`: defend red/blue obelisks by flag status.
pub fn bot_obelisk_seek_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_DEFENDKEYAREA_TIME};
    let team = bot_team(context, state);
    let status = if team == TEAM_RED {
        state.blue_flag_status * 2 + state.red_flag_status
    } else {
        state.red_flag_status * 2 + state.blue_flag_status
    };
    if status == 0 {
        let carrier = bot_team_flag_carrier_visible(host, context, state);
        if carrier >= 0 && state.ltg_type != BotLongTermGoal::TEAMACCOMPANY as i32 {
            bot_refuse_order(context, state);
            accompany(context, state, carrier);
            state.own_decision_time = own_decision_deadline(context.time);
        }
        return;
    }
    if status == 1 {
        if (state.own_decision_time as f64) < context.time {
            let goal = bot_enemy_flag(context, state);
            defend(context, state, &goal);
            state.own_decision_time = own_decision_deadline(context.time);
        }
        return;
    }
    let _ = TEAM_DEFENDKEYAREA_TIME;
}

/// `botObeliskRetreatGoals` (source no-op).
pub fn bot_obelisk_retreat_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    _host: &H,
    _context: &mut crate::behavior::q3::ai_context::GameAiContext,
    _state: &mut crate::behavior::q3::ai_state::BotState,
) {
}

/// `botGoHarvest`: harvester cube hunt (missionpack harvester).
pub fn bot_go_harvest<H: crate::behavior::q3::ai_combat::CombatHost>(
    _host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_HARVEST_TIME};
    if state.product != "missionpack" || context.game_type() != GT_HARVESTER {
        return;
    }
    decide_for_self(state);
    state.ltg_type = BotLongTermGoal::HARVEST as i32;
    state.team_goal_time = (context.time + TEAM_HARVEST_TIME as f64) as f32 as f64;
    state.harvest_away_time = 0.0;
    bot_set_team_status(context, state);
}

/// `botHarvesterSeekGoals`.
pub fn bot_harvester_seek_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    let _ = host;
    bot_go_harvest(host, context, state);
}

/// `botHarvesterRetreatGoals`.
pub fn bot_harvester_retreat_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    _host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    if state.ltg_type == BotLongTermGoal::HARVEST as i32 {
        state.team_goal_time = 0.0;
    }
}

/// `botTeamGoals`: dispatch to the gametype goal set.
pub fn bot_team_goals<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    retreat: bool,
) {
    if context.game_type() == GT_CTF {
        if retreat {
            bot_ctf_retreat_goals(host, context, state);
        } else {
            bot_ctf_seek_goals(host, context, state);
        }
    } else if state.product == "missionpack" {
        match context.game_type() {
            x if x == GT_1FCTF => {
                if retreat {
                    bot_1fctf_retreat_goals(host, context, state);
                } else {
                    bot_1fctf_seek_goals(host, context, state);
                }
            }
            x if x == GT_OBELISK => {
                if retreat {
                    bot_obelisk_retreat_goals(host, context, state);
                } else {
                    bot_obelisk_seek_goals(host, context, state);
                }
            }
            x if x == GT_HARVESTER => {
                if retreat {
                    bot_harvester_retreat_goals(host, context, state);
                } else {
                    bot_harvester_seek_goals(host, context, state);
                }
            }
            _ => {}
        }
    }
    state.order_time = 0.0;
}

#[cfg(test)]
mod nav_host_tests {
    use super::*;
    use crate::behavior::q3::ai_navigation::MovementHost;

    struct TravelHost {
        team_time: i32,
        enemy_time: i32,
    }

    impl MovementHost for TravelHost {
        fn point_area(&self, _origin: quake_contracts::math::Vec3) -> i32 {
            1
        }
        fn trace_areas(
            &self,
            _start: quake_contracts::math::Vec3,
            _end: quake_contracts::math::Vec3,
            _maximum: i64,
        ) -> Vec<(i32, quake_contracts::math::Vec3)> {
            Vec::new()
        }
        fn trace(
            &self,
            _start: quake_contracts::math::Vec3,
            end: quake_contracts::math::Vec3,
            pass_entity: i32,
            _mask: i32,
        ) -> crate::behavior::q3::game_host::ServerTraceResult {
            crate::behavior::q3::game_host::ServerTraceResult {
                solidity: "clear",
                fraction: 1.0,
                entity_num: pass_entity,
                end,
            }
        }
        fn point_contents(&self, _point: quake_contracts::math::Vec3) -> i32 {
            0
        }
        fn move_to_goal(
            &self,
            _result: &mut crate::behavior::q3::movement_state::BotMoveResult,
            _handle: i32,
            _goal: &crate::behavior::library::goals::BotGoal,
            _travel_flags: i32,
        ) {
        }
        fn move_in_direction(
            &self,
            _handle: i32,
            _direction: quake_contracts::math::Vec3,
            _speed: f64,
            _move_type: i32,
        ) -> bool {
            false
        }
        fn characteristic(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
            _index: crate::behavior::library::character::Characteristic,
        ) -> f64 {
            0.0
        }
        fn random(&self) -> f64 {
            0.0
        }
        fn crandom(&self) -> f64 {
            0.0
        }
        fn weapon_melee(&self, _state: &crate::behavior::q3::ai_state::BotState) -> bool {
            false
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn player_state(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
        ) -> crate::behavior::q3::ai_navigation::MovePlayerState {
            crate::behavior::q3::ai_navigation::MovePlayerState {
                origin: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                velocity: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                ground_entity_num: -1,
                pm_flags: 0,
                pm_time: 0,
                viewheight: 56.0,
                weapon: 0,
            }
        }
        fn enemy_origin(&self, _entity: i32) -> quake_contracts::math::Vec3 {
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        }
        fn travel_time(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
            goal_area: i32,
            _flags: i32,
        ) -> i32 {
            if goal_area == 10 {
                self.team_time
            } else {
                self.enemy_time
            }
        }
        fn area_reachability(&self, _area: i32) -> i32 {
            1
        }
    }

    #[test]
    fn nav_aware_restore_picks_alt_route_when_enemy_farther() {
        use crate::behavior::q3::ai_context::GameAiContext;
        use crate::behavior::q3::ai_state::BotState;
        use crate::behavior::q3::ai_definitions::BotLongTermGoal;
        let mut context = GameAiContext::new();
        context.cvar("sv_maxclients").integer_value = 8;
        context.deathmatch.gametype = GT_CTF;
        context
            .configstrings
            .insert(544, "\\n\\A\\t\\1\\".to_string());
        // Own (red) flag area 10, enemy (blue) area 11.
        context.deathmatch.ctf_red_flag.area = 10;
        context.deathmatch.ctf_blue_flag.area = 11;
        // Red alternate goals present so the pick has a target.
        context.deathmatch.blue_alternate_goals.push(
            crate::behavior::q3::navigation::AlternativeGoal {
                origin: quake_contracts::math::Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                area: 99,
                start_travel_time: 0,
                goal_travel_time: 0,
                extra_travel_time: 0,
            },
        );
        let mut state = BotState::new();
        state.client = 0;
        state.product = "baseq3".to_string();
        state.last_goal_decisionmaker = 3;
        state.last_goal_ltg_type = BotLongTermGoal::GETFLAG as i32;
        state.last_goal_teammate = 4;
        state.last_goal_team_goal.area = 5;
        // Enemy base farther than own base: alternate route.
        let host = TravelHost {
            team_time: 10,
            enemy_time: 20,
        };
        assert!(bot_set_last_ordered_task_with_nav(&host, &mut context, &mut state));
        assert!(state.ordered);
        assert_eq!(state.ltg_type, BotLongTermGoal::GETFLAG as i32);
        // Opposite team of RED is BLUE: blue alt goals feed alt_route_goal.
        assert_eq!(state.alt_route_goal.area, 99);
        // Enemy nearer: no alternate-route pick.
        let mut state = BotState::new();
        state.client = 0;
        state.product = "baseq3".to_string();
        state.last_goal_decisionmaker = 3;
        state.last_goal_ltg_type = BotLongTermGoal::GETFLAG as i32;
        state.last_goal_teammate = 4;
        state.last_goal_team_goal.area = 5;
        let host = TravelHost {
            team_time: 30,
            enemy_time: 20,
        };
        assert!(bot_set_last_ordered_task_with_nav(&host, &mut context, &mut state));
        assert_eq!(state.alt_route_goal.area, 0);
    }
}
