// SPDX-License-Identifier: GPL-2.0-or-later
//! Main frame helpers. Port of `bots/behavior/q3/ai-main.ts`
//! (think loop, team-leader helpers, setup/lifecycle,
//! startFrame, interbreeding).

pub const AI_FRAMES_PER_SECOND: f64 = 20.0;

pub const SETUP_CVARS: [(&str, &str); 8] = [
    ("bot_thinktime", "100"),
    ("bot_memorydump", "0"),
    ("bot_saveroutingcache", "0"),
    ("bot_pause", "0"),
    ("bot_report", "0"),
    ("bot_testsolid", "0"),
    ("bot_testclusters", "0"),
    ("bot_developer", "0"),
];

pub const INTERBREED_CVARS: [(&str, &str); 4] = [
    ("bot_interbreedchar", ""),
    ("bot_interbreedbots", "10"),
    ("bot_interbreedcycle", "20"),
    ("bot_interbreedwrite", ""),
];
pub const AI_FRAME_DURATION: f64 = 0.05;

pub fn ticks_per_frame(delta: f64) -> f64 {
    delta * AI_FRAMES_PER_SECOND
}

/// `startFrame` clock cell. Port of the pure scheduling half of
/// `GameAi::startFrame`/`scheduleThink` (`ai-main.ts`); the
/// library/navigation/observation dispatches remain staged.
pub struct GameAiClock {
    pub local_time_ms: i32,
    pub botlib_residual_ms: i32,
    pub last_bot_think_time: i32,
    pub thinktime_ms: i32,
}

pub struct ThinkWindow {
    pub elapsed_ms: i32,
    pub think_time_ms: i32,
    pub library_due: bool,
}

impl GameAiClock {
    pub fn new() -> Self {
        GameAiClock {
            local_time_ms: 0,
            botlib_residual_ms: 0,
            last_bot_think_time: 0,
            thinktime_ms: 0,
        }
    }

    /// TS throws unless the frame time is signed 32-bit ms.
    pub fn validate_frame_time(time_ms: i64) -> Result<i32, String> {
        if time_ms < i32::MIN as i64 || time_ms > i32::MAX as i64 {
            return Err("Bot frame time must be signed 32-bit milliseconds".to_string());
        }
        Ok(time_ms as i32)
    }

    /// Clamp `bot_thinktime` to 200ms (TS `startFrame`);
    /// returns true when a reschedule is due.
    pub fn set_thinktime(&mut self, value: i32) -> bool {
        self.thinktime_ms = value.min(200);
        if self.thinktime_ms != self.last_bot_think_time {
            self.last_bot_think_time = self.thinktime_ms;
            true
        } else {
            false
        }
    }

    /// `BotScheduleBotThink` residual for the nth active bot.
    pub fn schedule_residual(
        thinktime_ms: i32,
        bot_number: i32,
        num_bots: i32,
    ) -> Result<i32, String> {
        if num_bots == 0 {
            return Err("BotScheduleBotThink divides by zero with an active bot".to_string());
        }
        let product = (thinktime_ms as i64).wrapping_mul(bot_number as i64);
        Ok((product / num_bots as i64) as i32)
    }

    /// Advance the frame clock; returns the think window and
    /// whether the per-bot residual reached the think interval.
    pub fn start_frame(&mut self, time_ms: i32) -> ThinkWindow {
        let elapsed_ms = time_ms.wrapping_sub(self.local_time_ms);
        self.local_time_ms = time_ms;
        self.botlib_residual_ms = self.botlib_residual_ms.wrapping_add(elapsed_ms);
        let think_time_ms = if elapsed_ms > self.thinktime_ms {
            elapsed_ms
        } else {
            self.thinktime_ms
        };
        let library_due = self.botlib_residual_ms >= think_time_ms;
        if library_due {
            self.botlib_residual_ms = self.botlib_residual_ms.wrapping_sub(think_time_ms);
        }
        ThinkWindow {
            elapsed_ms,
            think_time_ms,
            library_due,
        }
    }

    /// Accumulate one bot's residual; true when it crosses the
    /// think interval (and subtracts it).
    pub fn bot_think_due(
        &mut self,
        residual_ms: &mut i32,
        elapsed_ms: i32,
        think_time_ms: i32,
    ) -> bool {
        *residual_ms = residual_ms.wrapping_add(elapsed_ms);
        if *residual_ms < think_time_ms {
            false
        } else {
            *residual_ms = residual_ms.wrapping_sub(think_time_ms);
            true
        }
    }
}

pub fn remove_color_escape_sequences(text: &str) -> String {
    let bytes: Vec<u8> = text.bytes().collect();
    let mut result = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let character = bytes[i];
        if character == 0 {
            break;
        }
        if i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if character == 94 && next != 0 && next != 94 {
                i += 2;
                continue;
            }
        }
        if character < 128 && character > 0x7e {
            i += 1;
            continue;
        }
        // Bytes above 127 pass through as latin-1-ish chars (VM signed char).
        result.push(character as char);
        i += 1;
    }
    result
}

/// `botTeamLeader`: resolves the team-leader name to a live
/// state cell.
pub fn bot_team_leader(
    states: &crate::behavior::q3::ai_state::BotStateStore,
    client_from_name: impl Fn(&str) -> i32,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    let client = client_from_name(&state.team_leader);
    if client < 0 {
        return false;
    }
    match states.get(client as usize) {
        Some(leader) => leader.inuse,
        None => false,
    }
}

/// `readSessionInteger`: source integer scan with RangeError on
/// truncation. Offsets are counted in bytes.
pub fn read_session_integer(text: &str, offset: &mut usize) -> Result<i32, String> {
    let bytes = text.as_bytes();
    let mut index = *offset;
    if index > bytes.len() {
        return Err("Bot session scan reads past its source string".to_string());
    }
    while index < bytes.len() {
        let byte = bytes[index];
        let signed = if byte < 128 {
            byte as i32
        } else {
            byte as i32 - 256
        };
        if signed > 32 {
            break;
        }
        if byte == 0 {
            return Ok(0);
        }
        index += 1;
    }
    if index == bytes.len() {
        return Ok(0);
    }
    let mut sign: i32 = 1;
    if bytes[index] == b'-' {
        sign = -1;
        index += 1;
    } else if bytes[index] == b'+' {
        index += 1;
    }
    let mut value: i32 = 0;
    loop {
        if index > bytes.len() {
            return Err("Bot session integer scan reads past its source string".to_string());
        }
        let byte = if index == bytes.len() {
            0
        } else {
            bytes[index]
        };
        index += 1;
        if !(48..=57).contains(&byte) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(byte as i32 - 48);
    }
    *offset = index;
    Ok(value.wrapping_mul(sign))
}

pub fn read_session(text: &str, state: &mut crate::behavior::q3::ai_state::BotState) {
    let truncated = &text.chars().take(1023).collect::<String>();
    let mut offset = 0usize;
    let read = |offset: &mut usize| read_session_integer(truncated, offset).unwrap_or(0);
    state.last_goal_decisionmaker = read(&mut offset);
    state.last_goal_ltg_type = read(&mut offset);
    state.last_goal_teammate = read(&mut offset);
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    goal.area = read(&mut offset);
    goal.entity = read(&mut offset);
    goal.flags = read(&mut offset);
    goal.item_info = read(&mut offset);
    goal.number = read(&mut offset);
    let mut next = |offset: &mut usize| {
        let scan = quake_core::game_numeric::scan_game_float(truncated, *offset);
        *offset = scan.next_offset;
        scan.value
    };
    for slot in [&mut goal.origin, &mut goal.mins, &mut goal.maxs] {
        slot.x = next(&mut offset) as f32;
        slot.y = next(&mut offset) as f32;
        slot.z = next(&mut offset) as f32;
    }
    if crate::behavior::library::goals::is_source_goal_number(goal.number) {
        goal.clear();
        state.last_goal_ltg_type =
            crate::behavior::q3::ai_definitions::BotLongTermGoal::NONE as i32;
        state.last_goal_decisionmaker = 0;
        state.last_goal_teammate = 0;
    }
    state.last_goal_team_goal.copy_from(&goal);
}

pub fn write_session(state: &crate::behavior::q3::ai_state::BotState) -> String {
    let goal = &state.last_goal_team_goal;
    format!(
        "{} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
        state.last_goal_decisionmaker,
        state.last_goal_ltg_type,
        state.last_goal_teammate,
        goal.area,
        goal.entity,
        goal.flags,
        goal.item_info,
        goal.number,
        goal.origin.x,
        goal.origin.y,
        goal.origin.z,
        goal.mins.x,
        goal.mins.y,
        goal.mins.z,
        goal.maxs.x,
        goal.maxs.y,
        goal.maxs.z,
    )
}

/// Host surface for the think drive (`GameAi.ai`).
pub trait AiHost {
    fn reset_input(&self, state: &mut crate::behavior::q3::ai_state::BotState);
    fn copy_player_state(&self, state: &mut crate::behavior::q3::ai_state::BotState);
    fn cur_player(
        &self,
        state: &crate::behavior::q3::ai_state::BotState,
    ) -> crate::behavior::q3::ai_navigation::MovePlayerState;
    fn next_console_message(&self, state: &mut crate::behavior::q3::ai_state::BotState) -> bool;
    fn user_command(&self, state: &mut crate::behavior::q3::ai_state::BotState);
    /// `chooseWeapon` — swap to the deathmatch-best weapon.
    fn choose_weapon(&self, state: &mut crate::behavior::q3::ai_state::BotState);
    fn time(&self) -> f64;
}

pub struct GameAi {
    pub context: crate::behavior::q3::ai_context::GameAiContext,
    pub clock: GameAiClock,
}

impl GameAi {
    pub fn new() -> Self {
        GameAi {
            context: crate::behavior::q3::ai_context::GameAiContext::new(),
            clock: GameAiClock::new(),
        }
    }

    /// `GameAi.ai` port: input reset, player-state copy, console
    /// drain, delta-angle wrap, `botDeathmatchAI` decision-tree
    /// dispatch, weapon select. The state lives in the store, so
    /// the deathmatch brain runs on a detached clone and writes
    /// back (mirrors the `botUpdateInput` detach in
    /// `emit_connected_inputs`).
    pub fn ai<
        H: AiHost
            + DeathmatchHost
            + crate::behavior::q3::ai_combat::EventHost
            + crate::behavior::q3::ai_combat::SnapshotHost
            + crate::behavior::q3::ai_combat::PlayerStateHost
            + crate::behavior::q3::ai_navigation::MovementHost
            + crate::behavior::q3::ai_navigation::AlternativeRouteHost
            + crate::behavior::q3::ai_decision::LtgHost
            + crate::behavior::q3::ai_decision::DecisionHost,
    >(
        &mut self,
        host: &mut H,
        client: i32,
        think_time: f64,
    ) {
        {
            let Some(state) = self.context.states.get_mut(client as usize) else {
                return;
            };
            host.reset_input(state);
            host.copy_player_state(state);
            while host.next_console_message(state) {}
            crate::behavior::q3::ai_input::bot_add_delta_angles(
                &mut state.viewangles,
                state.viewangle_speed,
            );
            // TS: `state.ltime = f(state.ltime + thinkTime)` and the
            // origin/eye copy from curPs (BotMoveFlag eye = origin+z
            // viewheight, area from point-area query).
            state.ltime = (state.ltime as f32 as f64) + think_time;
            let _ = AiHost::time(host);
            let player = host.cur_player(state);
            state.origin = player.origin;
            state.eye = quake_contracts::math::Vec3 {
                x: player.origin.x,
                y: player.origin.y,
                z: (player.origin.z as f64 + player.viewheight as f64) as f32,
            };
            state.area_num =
                crate::behavior::q3::ai_navigation::bot_point_area_num(host, state.origin);
        }
        let mut detached = {
            let Some(state) = self.context.states.get(client as usize) else {
                return;
            };
            state.clone()
        };
        bot_deathmatch_ai(&mut self.context, &mut detached, &mut *host);
        let Some(state) = self.context.states.get_mut(client as usize) else {
            return;
        };
        *state = detached;
        AiHost::choose_weapon(host, state);
        host.user_command(state);
        crate::behavior::q3::ai_input::bot_subtract_delta_angles(
            &mut state.viewangles,
            state.viewangle_speed,
        );
    }

    /// `GameAi.setup` port: register the setup cvars, clear the
    /// state store unless restarting, and initialize the
    /// library. The `MISSIONPACK` global stays with the library
    /// owner (`library.rs` exposes no mutable globals surface).
    pub fn setup(&mut self, restart: bool) -> bool {
        for (name, value) in SETUP_CVARS {
            self.context.cvar(name).register(name, None);
            let cell = self.context.cvar(name);
            cell.value = value.to_string();
            cell.integer_value = value.parse::<i32>().unwrap_or(0);
        }
        for (name, value) in INTERBREED_CVARS {
            self.context.cvar(name).register(name, None);
            let cell = self.context.cvar(name);
            cell.value = value.to_string();
            cell.integer_value = value.parse::<i32>().unwrap_or(0);
        }
        if restart {
            return true;
        }
        self.context.states.clear();
        self.initialize_library() == 0
    }

    /// `GameAi.initializeLibrary` port: forward the source
    /// cvars into the library variables, then `library.setup()`.
    pub fn initialize_library(&mut self) -> i32 {
        let read = |context: &crate::behavior::q3::ai_context::GameAiContext, name: &str| -> String {
            context
                .cvars
                .get(name)
                .map(|cell| cell.value.chars().take(143).collect())
                .unwrap_or_default()
        };
        let maxclients = read(&self.context, "sv_maxclients");
        self.context
            .library
            .variables
            .borrow_mut()
            .set("maxclients", if maxclients.is_empty() { "8" } else { &maxclients });
        self.context
            .library
            .variables
            .borrow_mut()
            .set("maxentities", &crate::behavior::q3::ai_state::MAX_GENTITIES.to_string());
        for name in ["sv_mapChecksum", "max_aaslinks", "max_levelitems"] {
            let value = read(&self.context, name);
            if !value.is_empty() {
                self.context
                    .library
                    .variables
                    .borrow_mut()
                    .set(name, &value);
            }
        }
        let gametype = read(&self.context, "g_gametype");
        let gametype = if gametype.is_empty() {
            "0".to_string()
        } else {
            gametype
        };
        self.context
            .library
            .variables
            .borrow_mut()
            .set("g_gametype", &gametype);
        let developer = self.context.cvar("bot_developer").value.clone();
        self.context
            .library
            .variables
            .borrow_mut()
            .set("bot_developer", &developer);
        self.context
            .library
            .variables
            .borrow_mut()
            .set("log", &gametype);
        if !read(&self.context, "bot_nochat").is_empty() {
            self.context
                .library
                .variables
                .borrow_mut()
                .set("nochat", "0");
        }
        for (source, destination) in [
            ("bot_visualizejumppads", "bot_visualizejumppads"),
            ("bot_forceclustering", "forceclustering"),
            ("bot_forcereachability", "forcereachability"),
            ("bot_forcewrite", "forcewrite"),
            ("bot_aasoptimize", "aasoptimize"),
            ("bot_saveroutingcache", "saveroutingcache"),
        ] {
            let value = read(&self.context, source);
            if !value.is_empty() {
                self.context
                    .library
                    .variables
                    .borrow_mut()
                    .set(destination, &value);
            }
        }
        let reload = read(&self.context, "bot_reloadcharacters");
        self.context
            .library
            .variables
            .borrow_mut()
            .set("bot_reloadcharacters", if reload.is_empty() { "0" } else { &reload });
        for (source, destination) in [
            ("fs_basepath", "basedir"),
            ("fs_game", "gamedir"),
            ("fs_cdpath", "cddir"),
        ] {
            let value = read(&self.context, source);
            if !value.is_empty() {
                self.context
                    .library
                    .variables
                    .borrow_mut()
                    .set(destination, &value);
            }
        }
        self.context.library.setup()
    }

    /// `GameAi.captureSaveState` port.
    pub fn capture_save_state(&self) -> serde_json::Value {
        serde_json::json!({
            "localTime": self.clock.local_time_ms,
            "botlibResidual": self.clock.botlib_residual_ms,
            "lastBotThinkTime": self.clock.last_bot_think_time,
            "context": self.context.capture_save_state(),
        })
    }

    /// `GameAi.restoreSaveState` port. The TS observation
    /// remap callback is internal to
    /// [`crate::behavior::q3::ai_context::GameAiContext::restore_save_state`].
    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = quake_persistence::save_value::SaveReader::with_path(value, "bot.ai");
        fn err(e: quake_persistence::save_value::SaveFormatError) -> String { e.to_string() }
        let number = |name: &str| {
            reader
                .field(name)
                .map_err(err)?
                .number()
                .map_err(err)
        };
        self.clock.local_time_ms = number("localTime")? as i32;
        self.clock.botlib_residual_ms = number("botlibResidual")? as i32;
        self.clock.last_bot_think_time = number("lastBotThinkTime")? as i32;
        let context = reader
            .field("context")
            .map_err(err)?
            .raw()
            .cloned()
            .ok_or_else(|| "bot.ai context is missing".to_string())?;
        self.context.restore_save_state(&context)
    }

    /// `GameAi.interbreeding` port. Shutdowns run through the
    /// [`LifecycleHost`]; console commands and level exits
    /// through the frame host.
    pub fn interbreeding<H: LifecycleHost + BotFrameHost>(&mut self, host: &mut H) {
        let name = self.context.cvar("bot_interbreedchar").value.clone();
        if name.is_empty() {
            return;
        }
        if self.context.game_type() != crate::behavior::q3::ai_orders::GT_TOURNAMENT {
            self.context.cvar("g_gametype").value = format!(
                "{}",
                crate::behavior::q3::ai_orders::GT_TOURNAMENT
            );
            host.exit_level();
            return;
        }
        let clients: Vec<i32> = (0..crate::behavior::q3::ai_chat::MAX_CLIENTS)
            .filter(|index| {
                self.context
                    .states
                    .get(*index as usize)
                    .is_some_and(|state| state.inuse)
            })
            .map(|index| index as i32)
            .collect();
        for client in clients {
            shutdown_client(&mut self.context, host, client, false);
        }
        self.context
            .library
            .variables
            .borrow_mut()
            .set("bot_reloadcharacters", "1");
        let count = self.context.cvar("bot_interbreedbots").integer_value;
        for index in 0..count {
            let offset = index.wrapping_mul(50);
            host.insert_console_command(&format!("addbot {} 4 free {} {}{}\n", name, offset, name, index));
        }
        self.context.cvar("bot_interbreedchar").value = String::new();
        self.context.interbreed = true;
    }

    /// `GameAi.interbreedEndMatch` port.
    pub fn interbreed_end_match(&mut self) {
        if !self.context.interbreed {
            return;
        }
        self.context.interbreed_match_count = self
            .context
            .interbreed_match_count
            .wrapping_add(1);
        let cycle = self.context.cvar("bot_interbreedcycle").integer_value;
        if self.context.interbreed_match_count < cycle {
            return;
        }
        self.context.interbreed_match_count = 0;
        let output = self.context.cvar("bot_interbreedwrite").value.clone();
        if !output.is_empty() {
            let mut best: Option<i32> = None;
            let mut best_rank = 0f64;
            for index in 0..crate::behavior::q3::ai_chat::MAX_CLIENTS {
                let rank = interbreed_rank(self.context.states.get(index as usize));
                if rank > best_rank {
                    best_rank = rank;
                    best = Some(index as i32);
                }
            }
            if let Some(client) = best {
                let gs = self
                    .context
                    .states
                    .get(client as usize)
                    .map(|state| state.gs)
                    .unwrap_or(0);
                self.context.library.goals.save_goal_fuzzy_logic(gs);
            }
            self.context.cvar("bot_interbreedwrite").value = String::new();
        }
        let ranks: Vec<f64> = interbreed_ranks(
            &self.context.states,
            crate::behavior::q3::ai_chat::MAX_CLIENTS as usize,
        );
        let selection = self
            .context
            .library
            .genetic_selection(&crate::behavior::library::genetic::GeneticInput::Slice(&ranks));
        if let crate::behavior::library::genetic::GeneticSelectionResult::Selected {
            parent1,
            parent2,
            child,
        } = selection
        {
            let (first_gs, second_gs, child_gs) = (
                self.context
                    .states
                    .get(parent1)
                    .map(|state| state.gs)
                    .unwrap_or(0),
                self.context
                    .states
                    .get(parent2)
                    .map(|state| state.gs)
                    .unwrap_or(0),
                self.context
                    .states
                    .get(child)
                    .map(|state| state.gs)
                    .unwrap_or(0),
            );
            // TS throws when the selected state is unallocated;
            // the goal library no-ops on an unknown handle, so
            // guard the interbreed call on allocated states.
            if self.context.states.get(parent1).is_some()
                && self.context.states.get(parent2).is_some()
                && self.context.states.get(child).is_some()
            {
                self.context
                    .library
                    .goals
                    .interbreed_goal_fuzzy_logic(first_gs, second_gs, child_gs);
                self.context
                    .library
                    .goals
                    .mutate_goal_fuzzy_logic(child_gs);
            }
        }
        for index in 0..self.context.states.slot_count() {
            if let Some(state) = self.context.states.get_mut(index) {
                state.num_kills = 0;
                state.num_deaths = 0;
            }
        }
    }
}

/// Host surface for `GameAi.startFrame` and interbreeding.
/// The world host implements spawn checks, connections,
/// navigation readiness, entity observations, and usercmd
/// emission; the brain drives the existing kernels.
pub trait BotFrameHost {
    fn check_bot_spawn(&mut self);
    fn connected(&self, client: i32) -> bool;
    fn navigation_ready(&self) -> bool;
    fn entity_observation(&self, index: i32) -> Option<crate::behavior::q3::observations::BotEntityUpdate>;
    fn send_user_command(&mut self, client: i32, command: &crate::behavior::q3::ai_input::InputUserCommand);
    /// `game.exitLevel()` for interbreeding.
    fn exit_level(&mut self);
    /// `host.insertConsoleCommand()` for interbreeding.
    fn insert_console_command(&mut self, command: &str);
}

impl GameAi {
    /// `GameAi.startFrame` port: spawn check, cvar updates,
    /// report/pause, library cadence with observations and
    /// goal items, per-bot think (`ai`), then `botUpdateInput`
    /// usercmd emission for connected bots.
    pub fn start_frame<
        H: AiHost
            + BotFrameHost
            + DeathmatchHost
            + crate::behavior::q3::ai_combat::EventHost
            + crate::behavior::q3::ai_combat::SnapshotHost
            + crate::behavior::q3::ai_combat::PlayerStateHost
            + crate::behavior::q3::ai_navigation::MovementHost
            + crate::behavior::q3::ai_navigation::AlternativeRouteHost
            + crate::behavior::q3::ai_decision::LtgHost
            + crate::behavior::q3::ai_decision::DecisionHost,
    >(
        &mut self,
        host: &mut H,
        time_ms: i32,
    ) -> bool {
        fn f(v: f64) -> f64 {
            v as f32 as f64
        }
        host.check_bot_spawn();
        for name in [
            "bot_rocketjump",
            "bot_grapple",
            "bot_fastchat",
            "bot_nochat",
            "bot_testrchat",
            "bot_thinktime",
            "bot_memorydump",
            "bot_saveroutingcache",
            "bot_pause",
            "bot_report",
        ] {
            self.context.cvar(name).update_from(None);
        }
        if self.context.cvar("bot_report").integer_value != 0 {
            bot_update_info_config_strings(&mut self.context);
        }
        if self.context.cvar("bot_pause").integer_value != 0 {
            let max = crate::behavior::q3::ai_chat::MAX_CLIENTS;
            for index in 0..max {
                let inuse = self
                    .context
                    .states
                    .get(index as usize)
                    .is_some_and(|state| state.inuse);
                if !inuse || !host.connected(index) {
                    continue;
                }
                let command = crate::behavior::q3::ai_input::InputUserCommand {
                    server_time: time_ms,
                    buttons: 0,
                    weapon: 0,
                    angles: quake_contracts::math::Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    forward_move: 0,
                    right_move: 0,
                    up_move: 0,
                };
                host.send_user_command(index, &command);
            }
            return true;
        }
        for name in ["bot_memorydump", "bot_saveroutingcache"] {
            if self.context.cvar(name).integer_value == 0 {
                continue;
            }
            if name == "bot_saveroutingcache" {
                self.context
                    .library
                    .engine_print("bot_saveroutingcache: routing cache files are not supported by this build\n");
            }
            let key = name.strip_prefix("bot_").unwrap_or(name);
            self.context
                .library
                .variables
                .borrow_mut()
                .set(key, "1");
            let cell = self.context.cvar(name);
            cell.value = "0".to_string();
            cell.integer_value = 0;
        }
        let thinktime_raw = self.context.cvar("bot_thinktime").integer_value;
        let thinktime = thinktime_raw.min(200);
        if thinktime_raw > 200 {
            let cell = self.context.cvar("bot_thinktime");
            cell.value = "200".to_string();
            cell.integer_value = 200;
        }
        self.clock.thinktime_ms = thinktime;
        if thinktime != self.clock.last_bot_think_time {
            self.clock.last_bot_think_time = thinktime;
            self.schedule_think();
        }
        let window = self.clock.start_frame(time_ms);
        if window.library_due {
            self.context
                .library
                .start_frame(f(f(time_ms as f64) / 1000.0));
            if !host.navigation_ready() {
                return false;
            }
            self.context.observations.invalidate();
            let library_time = self.context.library.time();
            for index in 0..crate::behavior::q3::ai_state::MAX_GENTITIES as i32 {
                let update = host.entity_observation(index);
                self.context
                    .observations
                    .update(index, update.as_ref(), library_time);
            }
            if self.context.regular_update_time < self.context.time {
                self.context.library.goals.update_entity_items();
                self.context.regular_update_time = f(self.context.time + f(0.3));
            }
        }
        self.context.time = self.context.library.time();
        let think_seconds = f(f(window.think_time_ms as f64) / 1000.0);
        let max = crate::behavior::q3::ai_chat::MAX_CLIENTS;
        for index in 0..max {
            let inuse = self
                .context
                .states
                .get(index as usize)
                .is_some_and(|state| state.inuse);
            if !inuse {
                continue;
            }
            // Per-bot residual lives on the state; the clock
            // helper advances it by the frame elapsed.
            let due = {
                let Some(state) = self.context.states.get_mut(index as usize) else {
                    continue;
                };
                let residual = state.bot_think_residual;
                // Inline GameAiClock::bot_think_due over the
                // owned residual cell.
                let advanced = residual.wrapping_add(window.elapsed_ms);
                if advanced < window.think_time_ms {
                    state.bot_think_residual = advanced;
                    false
                } else {
                    state.bot_think_residual = advanced.wrapping_sub(window.think_time_ms);
                    true
                }
            };
            if !due {
                continue;
            }
            if !host.navigation_ready() {
                return false;
            }
            if host.connected(index) {
                self.ai(host, index, think_seconds);
            }
        }
        self.emit_connected_inputs(host, time_ms, window.elapsed_ms);
        true
    }

    /// `botUpdateInput` emission for connected bots: the
    /// shared tail of `startFrame` (pause-zero and think-time
    /// halves excluded). Extracted so the emission is testable
    /// without the full world host.
    pub fn emit_connected_inputs(
        &mut self,
        host: &mut impl BotFrameHost,
        time_ms: i32,
        elapsed_ms: i32,
    ) {
        fn f(v: f64) -> f64 {
            v as f32 as f64
        }
        let max = crate::behavior::q3::ai_chat::MAX_CLIENTS;
        for index in 0..max {
            let inuse = self
                .context
                .states
                .get(index as usize)
                .is_some_and(|state| state.inuse);
            if !inuse || !host.connected(index) {
                continue;
            }
            // botUpdateInput kernel, then lift its command
            // into the host emission (the kernel drops the
            // usercmd; the host owns the mirror). The kernel
            // takes `&mut context` + `&mut state`; the state
            // lives in the store, so run it on a detached
            // clone and write back the view angles (its only
            // state write).
            {
                let cloned = self
                    .context
                    .states
                    .get(index as usize)
                    .cloned()
                    .expect("inuse state");
                let mut detached = cloned;
                crate::behavior::q3::ai_input::bot_update_input(
                    &mut self.context,
                    &mut detached,
                    f(f(time_ms as f64) / 1000.0),
                    f(f(elapsed_ms as f64) / 1000.0),
                );
                if let Some(state) = self.context.states.get_mut(index as usize) {
                    state.viewangles = detached.viewangles;
                }
            }
            let command = {
                let Some(state) = self.context.states.get(index as usize) else {
                    continue;
                };
                let client = state.client;
                let action = self.context.library.actions.get_input(
                    client as usize,
                    f(f(time_ms as f64) / 1000.0) as f32,
                );
                let input = crate::behavior::q3::ai_input::BotInput {
                    action_flags: action.action_flags,
                    weapon: state.weapon_num,
                    view_angles: state.viewangles,
                    direction: action.direction,
                    speed: action.speed as f64,
                };
                crate::behavior::q3::ai_input::bot_input_to_user_command(
                    &input,
                    quake_contracts::math::Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    time_ms,
                )
            };
            host.send_user_command(index, &command);
        }
    }

    /// `GameAi.scheduleThink` port.
    pub fn schedule_think(&mut self) {
        let thinktime = self
            .context
            .cvars
            .get("bot_thinktime")
            .map(|cell| cell.integer_value)
            .unwrap_or(0);
        let num_bots = self.context.num_bots;
        let mut bot_number: i32 = 0;
        for index in 0..self.context.states.slot_count() {
            let inuse = self
                .context
                .states
                .get(index)
                .is_some_and(|state| state.inuse);
            if !inuse {
                continue;
            }
            if num_bots == 0 {
                panic!("BotScheduleBotThink divides by zero with an active bot");
            }
            if let Some(state) = self.context.states.get_mut(index) {
                state.bot_think_residual = ((thinktime.wrapping_mul(bot_number)) as f64
                    / (num_bots as f64))
                    .trunc() as i32;
            }
            bot_number = bot_number.wrapping_add(1);
        }
    }
}

/// Interbreed rank: `2 * kills - deaths` (TS `Math.imul`).
pub fn interbreed_rank(state: Option<&crate::behavior::q3::ai_state::BotState>) -> f64 {
    match state {
        Some(state) if state.inuse => {
            ((state
                .num_kills
                .wrapping_mul(2)
                .wrapping_sub(state.num_deaths)) as f64)
        }
        _ => -1.0,
    }
}

pub fn interbreed_ranks(
    states: &crate::behavior::q3::ai_state::BotStateStore,
    count: usize,
) -> Vec<f64> {
    (0..count)
        .map(|index| interbreed_rank(states.get(index)))
        .collect()
}

/// Pure frame-gate slice of `GameAi.startFrame`: pause zeroing,
/// library cadence, per-bot residual gating. The cvar/observation/
/// navigation/user-command halves remain host-side.
pub struct StartFrameGate {
    pub elapsed_ms: i32,
    pub think_time_ms: i32,
    pub library_due: bool,
    pub per_bot_due: Vec<bool>,
    pub paused: bool,
}

/// Full frame gate with an explicit frame timestamp.
pub fn compute_frame(
    clock: &mut GameAiClock,
    time_ms: i32,
    thinktime_ms: i32,
    residuals: &mut [i32],
    connected: impl Fn(usize) -> bool,
    states_present: impl Fn(usize) -> bool,
) -> StartFrameGate {
    let window = clock.start_frame(time_ms);
    let mut per_bot_due = Vec::with_capacity(residuals.len());
    for (index, residual) in residuals.iter_mut().enumerate() {
        let live = states_present(index);
        let due = live && clock.bot_think_due(residual, window.elapsed_ms, window.think_time_ms);
        per_bot_due.push(due && connected(index));
    }
    StartFrameGate {
        elapsed_ms: window.elapsed_ms,
        think_time_ms: window.think_time_ms,
        library_due: window.library_due,
        per_bot_due,
        paused: false,
    }
}

pub enum SetupStage {
    Allocated,
    Character,
    Settings,
    GoalState,
    ItemWeights,
    WeaponState,
    WeaponWeights,
    ChatState,
    ChatFile,
    ChatGender,
    Published,
    MoveState,
    Walker,
    Counted,
    Scheduled,
    Interbred,
    Session,
    Complete,
}

impl SetupStage {
    pub fn name(self) -> &'static str {
        match self {
            SetupStage::Allocated => "allocated",
            SetupStage::Character => "character",
            SetupStage::Settings => "settings",
            SetupStage::GoalState => "goal-state",
            SetupStage::ItemWeights => "item-weights",
            SetupStage::WeaponState => "weapon-state",
            SetupStage::WeaponWeights => "weapon-weights",
            SetupStage::ChatState => "chat-state",
            SetupStage::ChatFile => "chat-file",
            SetupStage::ChatGender => "chat-gender",
            SetupStage::Published => "published",
            SetupStage::MoveState => "move-state",
            SetupStage::Walker => "walker",
            SetupStage::Counted => "counted",
            SetupStage::Scheduled => "scheduled",
            SetupStage::Interbred => "interbred",
            SetupStage::Session => "session",
            SetupStage::Complete => "complete",
        }
    }
}

/// `BotCharacteristic` indices (`ai-definitions.ts` == `character.rs`).
pub mod setup_index {
    pub const ITEM_WEIGHTS: usize = 40;
    pub const WEAPON_WEIGHTS: usize = 3;
    pub const CHAT_FILE: usize = 21;
    pub const CHAT_NAME: usize = 22;
    pub const GENDER: usize = 1;
    pub const WALKER: usize = 48;
}

pub struct ClientSetupInput {
    pub character_file: String,
    pub skill: f64,
    pub team: String,
    pub restart: bool,
}

/// Closure-driven setup driver mirroring `GameAi.setupClient`'s call
/// order. The host owns the library allocs; this driver owns the
/// ordering, error paths, and state publication. It stops at the
/// first failure (returning false) without recording a `Failed`
/// stage; [`BotRuntime::setup_client`] records the TS `Failed`
/// tails.
pub struct SetupDriver {
    pub load_character: Box<dyn Fn(&str, f64) -> usize>,
    pub alloc_goal_state: Box<dyn Fn(i32) -> i32>,
    pub character_string: Box<dyn Fn(usize, usize) -> String>,
    pub load_item_weights: Box<dyn Fn(i32, &str) -> i32>,
    pub alloc_weapon_state: Box<dyn Fn() -> i32>,
    pub load_weapon_weights: Box<dyn Fn(i32, &str) -> i32>,
    pub alloc_chat: Box<dyn Fn() -> i32>,
    pub load_chat_file: Box<dyn Fn(i32, &str, &str) -> bool>,
    pub set_gender: Box<dyn Fn(i32, &str)>,
    pub alloc_move_state: Box<dyn Fn() -> i32>,
    pub walker: Box<dyn Fn(usize) -> f64>,
    pub mutate_goal_fuzzy_logic: Box<dyn Fn(i32)>,
    pub test_i_chat: Box<dyn Fn() -> bool>,
    pub set_test_i_chat: Box<dyn Fn()>,
    pub schedule_think: Box<dyn Fn()>,
    pub read_session: Box<dyn Fn(&mut crate::behavior::q3::ai_state::BotState)>,
    pub print: Box<dyn Fn(&str)>,
}

impl SetupDriver {
    fn stage(state: &mut crate::behavior::q3::ai_state::BotState, stage: SetupStage) {
        state.setup = crate::behavior::q3::ai_state::BotSetupProgress::SettingUp {
            stage: stage.name(),
        };
    }

    /// Drives the full client setup; returns true on success.
    pub fn setup_client(
        &self,
        state: &mut crate::behavior::q3::ai_state::BotState,
        client: i32,
        settings: &ClientSetupInput,
        navigation_ready: bool,
        interbreed: bool,
    ) -> bool {
        Self::stage(state, SetupStage::Allocated);
        if !navigation_ready {
            (self.print)("^1Fatal: AAS not initialized\n");
            return false;
        }
        let character = (self.load_character)(&settings.character_file, settings.skill);
        if character == 0 {
            (self.print)(&format!(
                "^1Fatal: couldn't load skill {:?} from {}\n",
                settings.skill, settings.character_file
            ));
            return false;
        }
        state.character = character as i32;
        Self::stage(state, SetupStage::Character);
        state.settings.character_file = settings.character_file.clone();
        state.settings.skill = settings.skill as i32;
        state.settings.team = settings.team.clone();
        Self::stage(state, SetupStage::Settings);
        state.gs = (self.alloc_goal_state)(client);
        Self::stage(state, SetupStage::GoalState);
        let item_weights = (self.character_string)(character, setup_index::ITEM_WEIGHTS);
        if (self.load_item_weights)(state.gs, &item_weights) != 0 {
            return false;
        }
        Self::stage(state, SetupStage::ItemWeights);
        state.ws = (self.alloc_weapon_state)();
        Self::stage(state, SetupStage::WeaponState);
        let weapon_weights = (self.character_string)(character, setup_index::WEAPON_WEIGHTS);
        if (self.load_weapon_weights)(state.ws, &weapon_weights) != 0 {
            return false;
        }
        Self::stage(state, SetupStage::WeaponWeights);
        state.cs = (self.alloc_chat)();
        Self::stage(state, SetupStage::ChatState);
        let filename = (self.character_string)(character, setup_index::CHAT_FILE);
        let chat_name = (self.character_string)(character, setup_index::CHAT_NAME);
        if !(self.load_chat_file)(state.cs, &filename, &chat_name) {
            return false;
        }
        Self::stage(state, SetupStage::ChatFile);
        let gender = (self.character_string)(character, setup_index::GENDER);
        (self.set_gender)(state.cs, &gender);
        Self::stage(state, SetupStage::ChatGender);
        state.inuse = true;
        state.client = client;
        state.entity_num = client;
        state.setup_count = 4;
        state.enter_game_time = 0.0;
        Self::stage(state, SetupStage::Published);
        state.ms = (self.alloc_move_state)();
        Self::stage(state, SetupStage::MoveState);
        state.walker = (self.walker)(character);
        Self::stage(state, SetupStage::Walker);
        Self::stage(state, SetupStage::Counted);
        if (self.test_i_chat)() {
            (self.set_test_i_chat)();
        }
        (self.schedule_think)();
        Self::stage(state, SetupStage::Scheduled);
        if interbreed {
            (self.mutate_goal_fuzzy_logic)(state.gs);
        }
        Self::stage(state, SetupStage::Interbred);
        if settings.restart {
            (self.read_session)(state);
        }
        Self::stage(state, SetupStage::Complete);
        state.setup = crate::behavior::q3::ai_state::BotSetupProgress::Complete;
        true
    }
}

fn ascii_equal(first: &str, second: &str) -> bool {
    fn folded(text: &str) -> String {
        text.chars()
            .map(|c| {
                if ('A'..='Z').contains(&c) {
                    char::from_u32(c as u32 + 32).unwrap()
                } else {
                    c
                }
            })
            .collect()
    }
    folded(first) == folded(second)
}

/// `carrying` in pre-resolved field form (avoids holding a
/// state-store borrow across the goals/library calls).
pub fn carrying_fields(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    product: &str,
    red_flag: i32,
    blue_flag: i32,
    neutral_flag: i32,
    red_cube: i32,
    blue_cube: i32,
    colored: bool,
) -> String {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use crate::behavior::q3::ai_orders::{
        bot_1fctf_carrying_flag, bot_ctf_carrying_flag, bot_harvester_carrying_cubes, bot_team,
        GT_1FCTF, GT_CTF, GT_HARVESTER, TEAM_RED,
    };
    let info = context.client_info(client);
    let team = if context.game_type() < crate::behavior::q3::ai_orders::GT_TEAM {
        crate::behavior::q3::ai_orders::TEAM_FREE
    } else {
        crate::behavior::q3::ai_orders::team_from_config(client, &info)
    };
    let prefix = if colored {
        if team == TEAM_RED {
            "^1"
        } else {
            "^4"
        }
    } else {
        ""
    };
    if context.game_type() == GT_CTF
        && bot_ctf_carrying_flag(context.game_type(), red_flag, blue_flag) != 0
    {
        return format!("{}F ", prefix);
    }
    if product == "missionpack" {
        if context.game_type() == GT_1FCTF
            && bot_1fctf_carrying_flag(context.game_type(), neutral_flag)
        {
            return format!("{}F ", prefix);
        }
        if context.game_type() == GT_HARVESTER
            && bot_harvester_carrying_cubes(context.game_type(), red_cube, blue_cube)
        {
            let cubes = if team == TEAM_RED {
                red_cube
            } else {
                blue_cube
            };
            return quake_core::game_format::game_format(
                "%s%2d",
                &[
                    quake_core::game_format::GameFormatArgument::Text(prefix.to_string()),
                    quake_core::game_format::GameFormatArgument::Number(cubes as f64),
                ],
                32,
            );
        }
        let _ = BotInventory::REDCUBE;
    }
    "  ".to_string()
}

/// `actionDescription` in pre-resolved field form.
pub fn action_description_fields(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    ltg_type: i32,
    teammate: i32,
    team_goal_number: i32,
    team_goal_entity: i32,
    goal_stack: i32,
    with_goal: bool,
) -> String {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    match ltg_type {
        x if x == BotLongTermGoal::TEAMHELP as i32 => {
            format!(
                "helping {}",
                crate::behavior::q3::ai_orders::easy_client_name(context, teammate, 256)
            )
        }
        x if x == BotLongTermGoal::TEAMACCOMPANY as i32 => {
            format!(
                "accompanying {}",
                crate::behavior::q3::ai_orders::easy_client_name(context, teammate, 256)
            )
        }
        x if x == BotLongTermGoal::DEFENDKEYAREA as i32 => {
            format!(
                "defending {}",
                context.library.goals.goal_name(team_goal_number)
            )
        }
        x if x == BotLongTermGoal::GETITEM as i32 => {
            format!(
                "getting item {}",
                context.library.goals.goal_name(team_goal_number)
            )
        }
        x if x == BotLongTermGoal::KILL as i32 => {
            format!(
                "killing {}",
                crate::behavior::q3::ai_orders::client_name(context, team_goal_entity, 256)
            )
        }
        x if x == BotLongTermGoal::CAMP as i32 || x == BotLongTermGoal::CAMPORDER as i32 => {
            "camping".to_string()
        }
        x if x == BotLongTermGoal::PATROL as i32 => "patrolling".to_string(),
        x if x == BotLongTermGoal::GETFLAG as i32 => "capturing flag".to_string(),
        x if x == BotLongTermGoal::RUSHBASE as i32 => "rushing base".to_string(),
        x if x == BotLongTermGoal::RETURNFLAG as i32 => "returning flag".to_string(),
        x if x == BotLongTermGoal::ATTACKENEMYBASE as i32 => "attacking the enemy base".to_string(),
        x if x == BotLongTermGoal::HARVEST as i32 => "harvesting".to_string(),
        _ => {
            if !with_goal {
                return "roaming".to_string();
            }
            let goal = context.library.goals.get_top_goal(goal_stack);
            match goal {
                None => "roaming ".to_string(),
                Some(goal) => format!("roaming {}", context.library.goals.goal_name(goal.number)),
            }
        }
    }
}

/// `carrying`: flag/cube indicator for report lines.
pub fn carrying(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    colored: bool,
) -> String {
    use crate::behavior::q3::ai_orders::{
        bot_1fctf_carrying_flag_context, bot_ctf_carrying_flag_context,
        bot_harvester_carrying_cubes_context, bot_team, GT_1FCTF, GT_CTF, GT_HARVESTER, TEAM_RED,
    };
    let team = bot_team(context, state);
    let prefix = if colored {
        if team == TEAM_RED {
            "^1"
        } else {
            "^4"
        }
    } else {
        ""
    };
    if context.game_type() == GT_CTF
        && bot_ctf_carrying_flag_context(context, state)
            != crate::behavior::q3::ai_definitions::BotCtfFlag::NONE
    {
        return format!("{}F ", prefix);
    }
    if state.product == "missionpack" {
        if context.game_type() == GT_1FCTF && bot_1fctf_carrying_flag_context(context, state) {
            return format!("{}F ", prefix);
        }
        if context.game_type() == GT_HARVESTER
            && bot_harvester_carrying_cubes_context(context, state)
        {
            use crate::behavior::q3::ai_definitions::BotInventory;
            let index = if team == TEAM_RED {
                BotInventory::REDCUBE as usize
            } else {
                BotInventory::BLUECUBE as usize
            };
            let cubes = state.inventory.get(index).copied().unwrap_or(0);
            return quake_core::game_format::game_format(
                "%s%2d",
                &[
                    quake_core::game_format::GameFormatArgument::Text(prefix.to_string()),
                    quake_core::game_format::GameFormatArgument::Number(cubes as f64),
                ],
                32,
            );
        }
    }
    "  ".to_string()
}

/// `actionDescription`: long-term goal human text.
pub fn action_description(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    with_goal: bool,
) -> String {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    match state.ltg_type {
        x if x == BotLongTermGoal::TEAMHELP as i32 => {
            format!(
                "helping {}",
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 256)
            )
        }
        x if x == BotLongTermGoal::TEAMACCOMPANY as i32 => {
            format!(
                "accompanying {}",
                crate::behavior::q3::ai_orders::easy_client_name(context, state.teammate, 256)
            )
        }
        x if x == BotLongTermGoal::DEFENDKEYAREA as i32 => {
            format!(
                "defending {}",
                context.library.goals.goal_name(state.team_goal.number)
            )
        }
        x if x == BotLongTermGoal::GETITEM as i32 => {
            format!(
                "getting item {}",
                context.library.goals.goal_name(state.team_goal.number)
            )
        }
        x if x == BotLongTermGoal::KILL as i32 => {
            format!(
                "killing {}",
                crate::behavior::q3::ai_orders::client_name(context, state.team_goal.entity, 256)
            )
        }
        x if x == BotLongTermGoal::CAMP as i32 || x == BotLongTermGoal::CAMPORDER as i32 => {
            "camping".to_string()
        }
        x if x == BotLongTermGoal::PATROL as i32 => "patrolling".to_string(),
        x if x == BotLongTermGoal::GETFLAG as i32 => "capturing flag".to_string(),
        x if x == BotLongTermGoal::RUSHBASE as i32 => "rushing base".to_string(),
        x if x == BotLongTermGoal::RETURNFLAG as i32 => "returning flag".to_string(),
        x if x == BotLongTermGoal::ATTACKENEMYBASE as i32 => "attacking the enemy base".to_string(),
        x if x == BotLongTermGoal::HARVEST as i32 => "harvesting".to_string(),
        _ => {
            if !with_goal {
                return "roaming".to_string();
            }
            let goal = context.library.goals.get_top_goal(state.gs);
            match goal {
                None => "roaming ".to_string(),
                Some(goal) => format!("roaming {}", context.library.goals.goal_name(goal.number)),
            }
        }
    }
}

/// `botReportStatus`: one report line via the engine print route.
/// Report line fields resolved before any store borrow
/// is held; `botTeamplayReport` pre-resolves these.
pub fn format_report_line_fields(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    team_leader: &str,
    ltg_type: i32,
    teammate: i32,
    team_goal_number: i32,
    team_goal_entity: i32,
    goal_stack: i32,
    product: &str,
) -> String {
    format_report_line_fields_full(
        context,
        client,
        team_leader,
        ltg_type,
        teammate,
        team_goal_number,
        team_goal_entity,
        goal_stack,
        product,
        0,
        0,
        0,
        0,
        0,
    )
}

pub fn format_report_line_fields_full(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
    team_leader: &str,
    ltg_type: i32,
    teammate: i32,
    team_goal_number: i32,
    team_goal_entity: i32,
    goal_stack: i32,
    product: &str,
    red_flag: i32,
    blue_flag: i32,
    neutral_flag: i32,
    red_cube: i32,
    blue_cube: i32,
) -> String {
    let name = crate::behavior::q3::ai_orders::client_name(context, client, 256);
    quake_core::game_format::game_format(
        "%-20s%s%s: %s\n",
        &[
            quake_core::game_format::GameFormatArgument::Text(name.clone()),
            quake_core::game_format::GameFormatArgument::Text(if ascii_equal(&name, team_leader) {
                "L".to_string()
            } else {
                " ".to_string()
            }),
            quake_core::game_format::GameFormatArgument::Text(carrying_fields(
                context,
                client,
                product,
                red_flag,
                blue_flag,
                neutral_flag,
                red_cube,
                blue_cube,
                true,
            )),
            quake_core::game_format::GameFormatArgument::Text(action_description_fields(
                context,
                ltg_type,
                teammate,
                team_goal_number,
                team_goal_entity,
                goal_stack,
                false,
            )),
        ],
        2048,
    )
}

/// `botReportStatus`: one report line via the engine print route.
pub fn bot_report_status(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) {
    let line = format_report_line_fields_full(
        context,
        state.client,
        &state.team_leader,
        state.ltg_type,
        state.teammate,
        state.team_goal.number,
        state.team_goal.entity,
        state.gs,
        &state.product,
        state.red_flag_status,
        state.blue_flag_status,
        state.neutral_flag_status,
        state
            .inventory
            .get(crate::behavior::q3::ai_definitions::BotInventory::REDCUBE as usize)
            .copied()
            .unwrap_or(0),
        state
            .inventory
            .get(crate::behavior::q3::ai_definitions::BotInventory::BLUECUBE as usize)
            .copied()
            .unwrap_or(0),
    );
    context.library.engine_print(&line);
}

/// `botTeamplayReport`: red/blue report via engine print.
pub fn bot_teamplay_report(context: &mut crate::behavior::q3::ai_context::GameAiContext) {
    use crate::behavior::q3::ai_orders::{game_atoi, info_value_for_key, TEAM_BLUE, TEAM_RED};
    use crate::behavior::q3::ai_team::CS_PLAYERS;
    for team in [TEAM_RED, TEAM_BLUE] {
        context.library.engine_print(if team == TEAM_RED {
            "^1RED\n"
        } else {
            "^4BLUE\n"
        });
        let max_clients = context.sv_maxclients();
        for index in 0..max_clients.min(crate::behavior::q3::ai_chat::MAX_CLIENTS) as usize {
            let Some(state_ref) = context.states.get(index) else {
                continue;
            };
            if !state_ref.inuse {
                continue;
            }
            let info = context.client_info(index as i32);
            if info.is_empty() {
                continue;
            }
            if info_value_for_key(&info, "n").is_empty() {
                continue;
            }
            if game_atoi(&info_value_for_key(&info, "t")) != team {
                continue;
            }
            let fields = {
                let state = context.states.get(index).expect("state");
                (
                    state.client,
                    state.team_leader.clone(),
                    state.ltg_type,
                    state.teammate,
                    state.team_goal.number,
                    state.team_goal.entity,
                    state.gs,
                    state.product.clone(),
                    state.red_flag_status,
                    state.blue_flag_status,
                    state.neutral_flag_status,
                    state
                        .inventory
                        .get(crate::behavior::q3::ai_definitions::BotInventory::REDCUBE as usize)
                        .copied()
                        .unwrap_or(0),
                    state
                        .inventory
                        .get(crate::behavior::q3::ai_definitions::BotInventory::BLUECUBE as usize)
                        .copied()
                        .unwrap_or(0),
                )
            };
            let line = format_report_line_fields_full(
                context, fields.0, &fields.1, fields.2, fields.3, fields.4, fields.5, fields.6,
                &fields.7, fields.8, fields.9, fields.10, fields.11, fields.12,
            );
            context.library.engine_print(&line);
        }
    }
}

#[cfg(test)]
mod tests;

/// Host surface for the map/client lifecycle (`GameAi.loadMap`,
/// `GameAi.shutdownClient`, `GameAi.shutdown`). The library
/// move/goal/chat/weapon/character allocators and the cvar/file
/// halves stay host-side; this trait owns the free/reset/chat/
/// session/map-name calls the lifecycle drives.
pub trait LifecycleHost {
    fn mapname(&mut self) -> String;
    fn load_map(&mut self, name: &str);
    fn free_waypoints(&mut self, first: Option<usize>);
    fn reset_move_state(&mut self, ms: i32);
    fn reset_goal_state(&mut self, gs: i32);
    fn reset_weapon_state(&mut self, ws: i32);
    fn reset_avoid_goals(&mut self, gs: i32);
    fn reset_avoid_reach(&mut self, ms: i32);
    fn free_move_state(&mut self, ms: i32);
    fn free_goal_state(&mut self, gs: i32);
    fn free_chat(&mut self, cs: i32);
    fn free_weapon_state(&mut self, ws: i32);
    fn free_character(&mut self, character: i32);
    fn write_session(&mut self, state: &crate::behavior::q3::ai_state::BotState);
    fn chat_exit(&mut self, client: i32) -> bool;
    fn enter_chat_all(&mut self, cs: i32, client: i32);
    fn library_shutdown(&mut self);
}

/// `GameAiContext.resetState` port: free both waypoint lists,
/// reset decision state, and reset the move/goal/weapon
/// libraries (avoid lists included). Takes the extracted heap
/// cells (not `&mut BotState`) so callers holding the state
/// store behind a borrow can drive it safely.
pub fn reset_state(
    host: &mut impl LifecycleHost,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    let checkpoints = state.checkpoints;
    let patrol_points = state.patrol_points;
    let ms = state.ms;
    let gs = state.gs;
    let ws = state.ws;
    host.free_waypoints(checkpoints);
    host.free_waypoints(patrol_points);
    state.reset_decision_state();
    if ms != 0 {
        host.reset_move_state(ms);
    }
    if gs != 0 {
        host.reset_goal_state(gs);
    }
    if ws != 0 {
        host.reset_weapon_state(ws);
    }
    if gs != 0 {
        host.reset_avoid_goals(gs);
    }
    if ms != 0 {
        host.reset_avoid_reach(ms);
    }
}

/// `GameAi.loadMap` port: map-name load unless restart, per-bot
/// reset + setupCount 4, then the deathmatch setup.
pub fn load_map<H: LifecycleHost + crate::behavior::q3::ai_navigation::DeathmatchSetupHost>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    host: &mut H,
    restart: bool,
) -> bool {
    if !restart {
        let map_name = host.mapname();
        host.load_map(&map_name);
    }
    for index in 0..context.states.slot_count() {
        let cells = context.states.get(index).map(|state| {
            (
                state.inuse,
                state.checkpoints,
                state.patrol_points,
                state.ms,
                state.gs,
                state.ws,
            )
        });
        let Some((true, checkpoints, patrol_points, ms, gs, ws)) = cells else {
            continue;
        };
        host.free_waypoints(checkpoints);
        host.free_waypoints(patrol_points);
        if let Some(state) = context.states.get_mut(index) {
            state.reset_decision_state();
        }
        if ms != 0 {
            host.reset_move_state(ms);
        }
        if gs != 0 {
            host.reset_goal_state(gs);
        }
        if ws != 0 {
            host.reset_weapon_state(ws);
        }
        if gs != 0 {
            host.reset_avoid_goals(gs);
        }
        if ms != 0 {
            host.reset_avoid_reach(ms);
        }
        if let Some(state) = context.states.get_mut(index) {
            state.setup_count = 4;
        }
    }
    crate::behavior::q3::ai_navigation::bot_setup_deathmatch_ai(host, context);
    true
}

/// `GameAi.shutdownClient` port: optional session write, chat
/// exit + all-broadcast, library frees, waypoint/stack cleanup,
/// `state.clear()`, and the bot count decrement.
pub fn shutdown_client(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    host: &mut impl LifecycleHost,
    client: i32,
    restart: bool,
) -> bool {
    let cells = context.states.get(client as usize).map(|state| {
        (
            state.inuse,
            state.client,
            state.ms,
            state.gs,
            state.cs,
            state.ws,
            state.character,
            state.checkpoints,
            state.patrol_points,
        )
    });
    let Some((true, client, ms, gs, cs, ws, character, checkpoints, patrol_points)) = cells else {
        return false;
    };
    if restart {
        if let Some(state) = context.states.get(client as usize) {
            host.write_session(state);
        }
    }
    if host.chat_exit(client) {
        host.enter_chat_all(cs, client);
    }
    host.free_move_state(ms);
    host.free_goal_state(gs);
    host.free_chat(cs);
    host.free_weapon_state(ws);
    host.free_character(character);
    host.free_waypoints(checkpoints);
    host.free_waypoints(patrol_points);
    if let Some(state) = context.states.get_mut(client as usize) {
        state.clear();
    }
    context.num_bots = context.num_bots.wrapping_sub(1);
    true
}

/// `GameAi.shutdown` port: with restart, per-client
/// `shutdownClient`; otherwise the library shutdown.
pub fn shutdown(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    host: &mut impl LifecycleHost,
    restart: bool,
) -> bool {
    if restart {
        for index in 0..context.states.slot_count() {
            let inuse = context.states.get(index).is_some_and(|s| s.inuse);
            if inuse {
                shutdown_client(context, host, index as i32, restart);
            }
        }
    } else {
        host.library_shutdown();
    }
    true
}

impl GameAi {
    /// `GameAi.loadMap` over the owned context.
    pub fn load_map<H: LifecycleHost + crate::behavior::q3::ai_navigation::DeathmatchSetupHost>(
        &mut self,
        host: &mut H,
        restart: bool,
    ) -> bool {
        load_map(&mut self.context, host, restart)
    }

    /// `GameAi.shutdownClient` over the owned context.
    pub fn shutdown_client(
        &mut self,
        host: &mut impl LifecycleHost,
        client: i32,
        restart: bool,
    ) -> bool {
        shutdown_client(&mut self.context, host, client, restart)
    }

    /// `GameAi.shutdown` over the owned context.
    pub fn shutdown(&mut self, host: &mut impl LifecycleHost, restart: bool) -> bool {
        shutdown(&mut self.context, host, restart)
    }
}

#[cfg(test)]
mod setup_golden_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn progression_matches_oracle() {
        let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded = log.clone();
        let driver = SetupDriver {
            load_character: Box::new(move |_file, _skill| {
                recorded.borrow_mut().push("character".into());
                7
            }),
            alloc_goal_state: {
                let recorded = log.clone();
                Box::new(move |_client| {
                    recorded.borrow_mut().push("goal-state".into());
                    11
                })
            },
            character_string: {
                let recorded = log.clone();
                Box::new(move |_handle, id| {
                    recorded.borrow_mut().push(format!("charstr{}", id));
                    "x".into()
                })
            },
            load_item_weights: {
                let recorded = log.clone();
                Box::new(move |_gs, _name| {
                    recorded.borrow_mut().push("item-weights".into());
                    0
                })
            },
            alloc_weapon_state: {
                let recorded = log.clone();
                Box::new(move || {
                    recorded.borrow_mut().push("weapon-state".into());
                    9
                })
            },
            load_weapon_weights: {
                let recorded = log.clone();
                Box::new(move |_ws, _name| {
                    recorded.borrow_mut().push("weapon-weights".into());
                    0
                })
            },
            alloc_chat: {
                let recorded = log.clone();
                Box::new(move || {
                    recorded.borrow_mut().push("chat-state".into());
                    5
                })
            },
            load_chat_file: {
                let recorded = log.clone();
                Box::new(move |_cs, _f, _n| {
                    recorded.borrow_mut().push("chat-file".into());
                    true
                })
            },
            set_gender: {
                let recorded = log.clone();
                Box::new(move |_cs, _g| recorded.borrow_mut().push("chat-gender".into()))
            },
            alloc_move_state: {
                let recorded = log.clone();
                Box::new(move || {
                    recorded.borrow_mut().push("move-state".into());
                    3
                })
            },
            walker: {
                let recorded = log.clone();
                Box::new(move |_h| {
                    recorded.borrow_mut().push("walker".into());
                    0.25
                })
            },
            mutate_goal_fuzzy_logic: {
                let recorded = log.clone();
                Box::new(move |gs| recorded.borrow_mut().push(format!("mutate-fuzzy:{}", gs)))
            },
            test_i_chat: {
                let recorded = log.clone();
                Box::new(move || {
                    recorded.borrow_mut().push("counted".into());
                    true
                })
            },
            set_test_i_chat: {
                let recorded = log.clone();
                Box::new(move || recorded.borrow_mut().push("counted:set".into()))
            },
            schedule_think: {
                let recorded = log.clone();
                Box::new(move || recorded.borrow_mut().push("scheduled".into()))
            },
            read_session: {
                let recorded = log.clone();
                Box::new(move |_state| recorded.borrow_mut().push("session".into()))
            },
            print: Box::new(|_| {}),
        };
        let mut state = crate::behavior::q3::ai_state::BotState::new();
        let settings = ClientSetupInput {
            character_file: "a.txt".into(),
            skill: 1.0,
            team: "free".into(),
            restart: true,
        };
        assert!(driver.setup_client(&mut state, 3, &settings, true, false));
        // stage names recorded through `state.setup` transitions end at complete
        assert!(matches!(
            state.setup,
            crate::behavior::q3::ai_state::BotSetupProgress::Complete
        ));
        let seen = log.borrow().clone();
        assert_eq!(
            seen,
            vec![
                "character",
                "goal-state",
                "charstr40",
                "item-weights",
                "weapon-state",
                "charstr3",
                "weapon-weights",
                "chat-state",
                "charstr21",
                "charstr22",
                "chat-file",
                "charstr1",
                "chat-gender",
                "move-state",
                "walker",
                "counted",
                "counted:set",
                "scheduled",
                "session",
            ]
        );
        assert_eq!(state.character, 7);
        assert_eq!(state.gs, 11);
        assert_eq!(state.ws, 9);
        assert_eq!(state.cs, 5);
        assert_eq!(state.ms, 3);
        assert!((state.walker - 0.25).abs() < 1e-12);
        assert!(state.inuse);
        assert_eq!(state.client, 3);
        assert_eq!(state.setup_count, 4);
    }

    #[test]
    fn missing_navigation_fails_early() {
        let driver = SetupDriver {
            load_character: Box::new(|_, _| 0),
            alloc_goal_state: Box::new(|_| 0),
            character_string: Box::new(|_, _| String::new()),
            load_item_weights: Box::new(|_, _| 0),
            alloc_weapon_state: Box::new(|| 0),
            load_weapon_weights: Box::new(|_, _| 0),
            alloc_chat: Box::new(|| 0),
            load_chat_file: Box::new(|_, _, _| true),
            set_gender: Box::new(|_, _| {}),
            alloc_move_state: Box::new(|| 0),
            walker: Box::new(|_| 0.0),
            mutate_goal_fuzzy_logic: Box::new(|_| {}),
            test_i_chat: Box::new(|| false),
            set_test_i_chat: Box::new(|| {}),
            schedule_think: Box::new(|| {}),
            read_session: Box::new(|_| {}),
            print: Box::new(|_| {}),
        };
        let mut state = crate::behavior::q3::ai_state::BotState::new();
        let settings = ClientSetupInput {
            character_file: "a.txt".into(),
            skill: 1.0,
            team: "free".into(),
            restart: false,
        };
        assert!(!driver.setup_client(&mut state, 3, &settings, false, false));
        assert!(matches!(
            state.setup,
            crate::behavior::q3::ai_state::BotSetupProgress::SettingUp { stage: "allocated" }
        ));
    }
}

#[cfg(test)]
mod lifecycle_golden_tests {
    use super::*;
    use std::cell::RefCell;

    struct ScriptHost {
        log: RefCell<Vec<String>>,
        map: String,
    }

    impl LifecycleHost for ScriptHost {
        fn mapname(&mut self) -> String {
            self.map.clone()
        }
        fn load_map(&mut self, name: &str) {
            self.log.borrow_mut().push(format!("loadMap:{}", name));
        }
        fn free_waypoints(&mut self, first: Option<usize>) {
            let head = first
                .map(|index| index.to_string())
                .unwrap_or_else(|| "-".into());
            self.log
                .borrow_mut()
                .push(format!("freeWaypoints:{}", head));
        }
        fn reset_move_state(&mut self, ms: i32) {
            self.log.borrow_mut().push(format!("resetMove:{}", ms));
        }
        fn reset_goal_state(&mut self, gs: i32) {
            self.log.borrow_mut().push(format!("resetGoal:{}", gs));
        }
        fn reset_weapon_state(&mut self, ws: i32) {
            self.log.borrow_mut().push(format!("resetWeapon:{}", ws));
        }
        fn reset_avoid_goals(&mut self, gs: i32) {
            self.log
                .borrow_mut()
                .push(format!("resetAvoidGoals:{}", gs));
        }
        fn reset_avoid_reach(&mut self, ms: i32) {
            self.log
                .borrow_mut()
                .push(format!("resetAvoidReach:{}", ms));
        }
        fn free_move_state(&mut self, ms: i32) {
            self.log.borrow_mut().push(format!("freeMove:{}", ms));
        }
        fn free_goal_state(&mut self, gs: i32) {
            self.log.borrow_mut().push(format!("freeGoal:{}", gs));
        }
        fn free_chat(&mut self, cs: i32) {
            self.log.borrow_mut().push(format!("freeChat:{}", cs));
        }
        fn free_weapon_state(&mut self, ws: i32) {
            self.log.borrow_mut().push(format!("freeWeapon:{}", ws));
        }
        fn free_character(&mut self, character: i32) {
            self.log
                .borrow_mut()
                .push(format!("freeChar:{}", character));
        }
        fn write_session(&mut self, state: &crate::behavior::q3::ai_state::BotState) {
            self.log
                .borrow_mut()
                .push(format!("writeSession:{}", state.client));
        }
        fn chat_exit(&mut self, client: i32) -> bool {
            self.log.borrow_mut().push(format!("chatExit:{}", client));
            true
        }
        fn enter_chat_all(&mut self, cs: i32, client: i32) {
            self.log
                .borrow_mut()
                .push(format!("enterChatAll:{}:{}", cs, client));
        }
        fn library_shutdown(&mut self) {
            self.log.borrow_mut().push("libraryShutdown".into());
        }
    }

    impl crate::behavior::q3::ai_navigation::DeathmatchSetupHost for ScriptHost {
        fn cvar_integer(&self, _name: &str) -> Option<i32> {
            None
        }
        fn register_cvar(&self, _name: &str, _value: &str) {}
        fn level_goal(&self, _name: &str) -> Option<crate::behavior::q3::ai_state::BotGoalState> {
            None
        }
        fn missionpack(&self) -> bool {
            false
        }
        fn bsp_model_max(&self) -> i32 {
            0
        }
        fn init_waypoints(&self, _context: &mut crate::behavior::q3::ai_context::GameAiContext) {}
    }

    fn two_bots() -> crate::behavior::q3::ai_context::GameAiContext {
        let mut context = crate::behavior::q3::ai_context::GameAiContext::new();
        context.num_bots = 2;
        let first = context.states.acquire(0);
        first.inuse = true;
        first.client = 0;
        first.entity_num = 0;
        first.ms = 3;
        first.gs = 11;
        first.cs = 5;
        first.ws = 9;
        first.character = 7;
        first.setup_count = 9;
        let last = context.states.acquire(2);
        last.inuse = true;
        last.client = 2;
        last.entity_num = 2;
        last.ms = 4;
        last.gs = 12;
        last.cs = 6;
        last.ws = 10;
        last.character = 8;
        last.setup_count = 9;
        context
    }

    #[test]
    fn lifecycle_order_matches_oracle() {
        let mut host = ScriptHost {
            log: RefCell::new(Vec::new()),
            map: "q3dm1".into(),
        };
        let mut context = two_bots();
        assert!(load_map(&mut context, &mut host, false));
        assert_eq!(context.states.get(0).expect("bot").setup_count, 4);
        assert_eq!(context.states.get(2).expect("bot").setup_count, 4);
        assert!(shutdown_client(&mut context, &mut host, 0, true));
        assert_eq!(context.num_bots, 1);
        assert!(!shutdown_client(&mut context, &mut host, 1, true));
        assert!(shutdown(&mut context, &mut host, false));
        assert!(shutdown(&mut context, &mut host, true));
        assert!(host.log.borrow().is_empty() == false);
        let seen = host.log.borrow().clone();
        assert_eq!(
            seen,
            vec![
                "loadMap:q3dm1",
                "freeWaypoints:-",
                "freeWaypoints:-",
                "resetMove:3",
                "resetGoal:11",
                "resetWeapon:9",
                "resetAvoidGoals:11",
                "resetAvoidReach:3",
                "freeWaypoints:-",
                "freeWaypoints:-",
                "resetMove:4",
                "resetGoal:12",
                "resetWeapon:10",
                "resetAvoidGoals:12",
                "resetAvoidReach:4",
                "writeSession:0",
                "chatExit:0",
                "enterChatAll:5:0",
                "freeMove:3",
                "freeGoal:11",
                "freeChat:5",
                "freeWeapon:9",
                "freeChar:7",
                "freeWaypoints:-",
                "freeWaypoints:-",
                "libraryShutdown",
                "writeSession:2",
                "chatExit:2",
                "enterChatAll:6:2",
                "freeMove:4",
                "freeGoal:12",
                "freeChat:6",
                "freeWeapon:10",
                "freeChar:8",
                "freeWaypoints:-",
                "freeWaypoints:-",
            ]
        );
    }
}

/// Game-side externals borrowed by the production [`BotRuntime`].
/// These are the `SourceBotGame`/`GameAiHost` surfaces (engine
/// print, map load, session files, chat exit/broadcast) that have
/// no library counterpart.
pub struct RuntimeHost {
    pub print: Box<dyn Fn(&str)>,
    pub load_map_name: Box<dyn Fn(&str) -> i32>,
    pub read_session: Box<dyn Fn(&mut crate::behavior::q3::ai_state::BotState)>,
    pub write_session: Box<dyn Fn(&crate::behavior::q3::ai_state::BotState)>,
    pub chat_exit: Box<dyn Fn(i32) -> bool>,
    pub enter_chat_all: Box<dyn Fn(i32, i32)>,
    pub chat_test: Box<dyn Fn(&mut crate::behavior::q3::ai_state::BotState)>,
    pub missionpack: bool,
}

/// Production composition of the borrowed `GameAiContext` trio:
/// the owned `BotLibrary`, the AI context shell, and the
/// game-side externals. Mirrors the TS `GameAi` ctor shape
/// (context borrows game/library/host).
pub struct BotRuntime {
    pub library: crate::behavior::q3::library::BotLibrary,
    /// Borrowed-sharing cell (as in TS, where the context borrows
    /// game/library/host): the free lifecycle fns take the
    /// context and the host as separate borrows.
    pub context: std::rc::Rc<std::cell::RefCell<crate::behavior::q3::ai_context::GameAiContext>>,
    pub host: RuntimeHost,
}

impl BotRuntime {
    pub fn new(library: crate::behavior::q3::library::BotLibrary, host: RuntimeHost) -> Self {
        BotRuntime {
            library,
            context: std::rc::Rc::new(std::cell::RefCell::new(
                crate::behavior::q3::ai_context::GameAiContext::new(),
            )),
            host,
        }
    }

    fn failed(
        state: &mut crate::behavior::q3::ai_state::BotState,
        stage: &'static str,
        error_code: i32,
    ) {
        state.setup = crate::behavior::q3::ai_state::BotSetupProgress::Failed { stage, error_code };
    }

    /// `GameAi.setupClient` over the real library: identical stage
    /// order and failure paths to [`SetupDriver`], with the
    /// `BotSetupProgress::Failed` tails the TS code records.
    pub fn setup_client(
        &mut self,
        client: i32,
        settings: &ClientSetupInput,
        navigation_ready: bool,
        interbreed: bool,
    ) -> bool {
        {
            self.context.borrow_mut().states.acquire(client as usize);
        }
        let inuse = self
            .context
            .borrow()
            .states
            .get(client as usize)
            .is_some_and(|s| s.inuse);
        if inuse {
            (self.host.print)(&format!(
                "^1Fatal: BotAISetupClient: client {} already setup\n",
                client
            ));
            return false;
        }
        let mut set_stage = |runtime: &mut BotRuntime, stage: SetupStage| {
            if let Some(state) = runtime.context.borrow_mut().states.get_mut(client as usize) {
                state.setup = crate::behavior::q3::ai_state::BotSetupProgress::SettingUp {
                    stage: stage.name(),
                };
            }
        };
        set_stage(self, SetupStage::Allocated);
        if !navigation_ready {
            (self.host.print)("^1Fatal: AAS not initialized\n");
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                Self::failed(state, "aas", 0);
            }
            return false;
        }
        let character = match self
            .library
            .characters
            .load(&settings.character_file, settings.skill)
        {
            Ok(handle) => handle,
            Err(_) => {
                (self.host.print)(&format!(
                    "^1Fatal: couldn't load skill {:?} from {}\n",
                    settings.skill, settings.character_file
                ));
                if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                    Self::failed(state, "character", 0);
                }
                return false;
            }
        };
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.character = character as i32;
        }
        set_stage(self, SetupStage::Character);
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.settings.character_file = settings.character_file.clone();
            state.settings.skill = settings.skill as i32;
            state.settings.team = settings.team.clone();
        }
        set_stage(self, SetupStage::Settings);
        let gs = self.library.goals.alloc_goal_state(client);
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.gs = gs;
        }
        set_stage(self, SetupStage::GoalState);
        let item_weights = self
            .library
            .characters
            .string(character, setup_index::ITEM_WEIGHTS);
        let item_weights = item_weights[..item_weights.len().min(143)].to_string();
        let item_error = self.library.goals.load_item_weights(gs, &item_weights);
        if item_error != 0 {
            self.library.goals.free_goal_state(gs);
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                Self::failed(state, "item-weights", item_error);
            }
            return false;
        }
        set_stage(self, SetupStage::ItemWeights);
        let ws = self.library.weapons.allocate_state();
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.ws = ws as i32;
        }
        set_stage(self, SetupStage::WeaponState);
        let weapon_weights = self
            .library
            .characters
            .string(character, setup_index::WEAPON_WEIGHTS);
        let weapon_weights = weapon_weights[..weapon_weights.len().min(143)].to_string();
        let weapon_error = self.library.weapons.load_weights(ws, &weapon_weights) as i32;
        if weapon_error != 0 {
            self.library.goals.free_goal_state(gs);
            self.library.weapons.free_state(ws);
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                Self::failed(state, "weapon-weights", weapon_error);
            }
            return false;
        }
        set_stage(self, SetupStage::WeaponWeights);
        let cs = self.library.chat.allocate();
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.cs = cs as i32;
        }
        set_stage(self, SetupStage::ChatState);
        let filename = self
            .library
            .characters
            .string(character, setup_index::CHAT_FILE);
        let chat_name = self
            .library
            .characters
            .string(character, setup_index::CHAT_NAME);
        let filename = filename[..filename.len().min(143)].to_string();
        let chat_name = chat_name[..chat_name.len().min(143)].to_string();
        let loaded = self.library.chat.load_chat_file(
            cs,
            &crate::behavior::library::chat_data::ChatTextSource::Text(&filename),
            &crate::behavior::library::chat_data::ChatTextSource::Text(&chat_name),
        );
        if !loaded {
            self.library.chat.free(cs);
            self.library.goals.free_goal_state(gs);
            self.library.weapons.free_state(ws);
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                Self::failed(state, "chat-file", 8);
            }
            return false;
        }
        set_stage(self, SetupStage::ChatFile);
        let gender = self
            .library
            .characters
            .string(character, setup_index::GENDER);
        let gender = gender[..gender.len().min(143)].to_string();
        let gender_value = if gender.starts_with('f') || gender.starts_with('F') {
            crate::behavior::library::chat::CHAT_FEMALE
        } else if gender.starts_with('m') || gender.starts_with('M') {
            crate::behavior::library::chat::CHAT_MALE
        } else {
            crate::behavior::library::chat::CHAT_GENDERLESS
        };
        self.library.chat.set_gender(cs, gender_value);
        set_stage(self, SetupStage::ChatGender);
        let now = self.context.borrow().time;
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.inuse = true;
            state.client = client;
            state.entity_num = client;
            state.setup_count = 4;
        }
        set_stage(self, SetupStage::Published);
        let ms = self.library.move_states.allocate();
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.ms = ms;
        }
        set_stage(self, SetupStage::MoveState);
        let walker =
            self.library
                .characters
                .bounded_float(character, setup_index::WALKER, 0.0, 1.0);
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.walker = walker;
        }
        set_stage(self, SetupStage::Walker);
        let num_bots = self.context.borrow().num_bots;
        self.context.borrow_mut().num_bots = num_bots.wrapping_add(1);
        set_stage(self, SetupStage::Counted);
        let want_chat_test = self
            .context
            .borrow()
            .cvars
            .get("bot_testichat")
            .is_some_and(|cell| cell.integer_value != 0);
        if want_chat_test {
            self.library
                .variables
                .borrow_mut()
                .set("bot_testichat", "1");
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                (self.host.chat_test)(state);
            }
        }
        self.schedule_think();
        set_stage(self, SetupStage::Scheduled);
        if interbreed {
            self.library.goals.mutate_goal_fuzzy_logic(gs);
        }
        set_stage(self, SetupStage::Interbred);
        if settings.restart {
            if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
                (self.host.read_session)(state);
            }
        }
        let mut context = self.context.borrow_mut();
        if let Some(state) = context.states.get_mut(client as usize) {
            state.setup = crate::behavior::q3::ai_state::BotSetupProgress::Complete;
        }
        true
    }

    /// `GameAi.scheduleThink` port: residual stagger over the
    /// active bot order; panics on divide-by-zero with an active
    /// bot, exactly like the TS code.
    fn schedule_think(&mut self) {
        let thinktime = self
            .context
            .borrow()
            .cvars
            .get("bot_thinktime")
            .map(|cell| cell.integer_value)
            .unwrap_or(0);
        let num_bots = self.context.borrow().num_bots;
        let mut bot_number: i32 = 0;
        let mut context = self.context.borrow_mut();
        for index in 0..context.states.slot_count() {
            let inuse = context.states.get(index).is_some_and(|s| s.inuse);
            if !inuse {
                continue;
            }
            if num_bots == 0 {
                panic!("BotScheduleBotThink divides by zero with an active bot");
            }
            if let Some(state) = context.states.get_mut(index) {
                state.bot_think_residual = ((thinktime.wrapping_mul(bot_number)) as f64
                    / (num_bots as f64))
                    .trunc() as i32;
            }
            bot_number = bot_number.wrapping_add(1);
        }
    }
}

impl BotRuntime {
    /// `GameAi.loadMap` over the shared runtime: short borrows so
    /// the library calls and heap frees never overlap the
    /// context `RefCell`.
    pub fn load_map(&mut self, restart: bool) -> bool {
        if !restart {
            let name = self
                .context
                .borrow()
                .cvars
                .get("mapname")
                .map(|cell| cell.value.clone())
                .unwrap_or_default();
            let _ = (self.host.load_map_name)(&name);
        }
        let cells: Vec<(usize, Option<usize>, Option<usize>, i32, i32, i32)> = {
            let context = self.context.borrow();
            (0..context.states.slot_count())
                .filter_map(|index| {
                    context
                        .states
                        .get(index)
                        .filter(|state| state.inuse)
                        .map(|state| {
                            (
                                index,
                                state.checkpoints,
                                state.patrol_points,
                                state.ms,
                                state.gs,
                                state.ws,
                            )
                        })
                })
                .collect()
        };
        for (index, checkpoints, patrol_points, ms, gs, ws) in cells {
            crate::behavior::q3::ai_navigation::bot_free_waypoints(
                &mut self.context.borrow_mut(),
                checkpoints,
            );
            crate::behavior::q3::ai_navigation::bot_free_waypoints(
                &mut self.context.borrow_mut(),
                patrol_points,
            );
            if let Some(state) = self.context.borrow_mut().states.get_mut(index) {
                state.reset_decision_state();
            }
            if ms != 0 {
                self.library.move_states.reset(ms);
            }
            if gs != 0 {
                self.library.goals.reset_goal_state(gs);
            }
            if ws != 0 {
                self.library.weapons.reset_state(ws as usize);
            }
            if gs != 0 {
                self.library.goals.reset_avoid_goals(gs);
            }
            if ms != 0 {
                self.library.move_states.reset_avoid_reach(ms);
            }
            if let Some(state) = self.context.borrow_mut().states.get_mut(index) {
                state.setup_count = 4;
            }
        }
        // Value-copied adapter: the DeathmatchSetupHost reads here
        // must not borrow the context while the deathmatch write
        // borrow is live.
        let (gametype, maxclients) = {
            let context = self.context.borrow();
            (
                context
                    .cvars
                    .get("g_gametype")
                    .map(|cell| cell.integer_value)
                    .unwrap_or(0),
                context
                    .cvars
                    .get("sv_maxclients")
                    .map(|cell| cell.integer_value)
                    .unwrap_or(0),
            )
        };
        let missionpack = self.host.missionpack;
        struct SetupAdapter {
            gametype: i32,
            maxclients: i32,
            missionpack: bool,
        }
        impl crate::behavior::q3::ai_navigation::DeathmatchSetupHost for SetupAdapter {
            fn cvar_integer(&self, name: &str) -> Option<i32> {
                match name {
                    "g_gametype" => Some(self.gametype),
                    "sv_maxclients" => Some(self.maxclients),
                    _ => None,
                }
            }
            fn register_cvar(&self, _name: &str, _value: &str) {}
            fn level_goal(
                &self,
                _name: &str,
            ) -> Option<crate::behavior::q3::ai_state::BotGoalState> {
                None
            }
            fn missionpack(&self) -> bool {
                self.missionpack
            }
            fn bsp_model_max(&self) -> i32 {
                0
            }
            fn init_waypoints(
                &self,
                _context: &mut crate::behavior::q3::ai_context::GameAiContext,
            ) {
            }
        }
        crate::behavior::q3::ai_navigation::bot_setup_deathmatch_ai(
            &SetupAdapter {
                gametype,
                maxclients,
                missionpack,
            },
            &mut self.context.borrow_mut(),
        );
        true
    }

    /// `GameAi.shutdownClient` over the shared runtime.
    pub fn shutdown_client(&mut self, client: i32, restart: bool) -> bool {
        let cells = self
            .context
            .borrow()
            .states
            .get(client as usize)
            .map(|state| {
                (
                    state.inuse,
                    state.client,
                    state.ms,
                    state.gs,
                    state.cs,
                    state.ws,
                    state.character,
                    state.checkpoints,
                    state.patrol_points,
                )
            });
        let Some((true, _, ms, gs, cs, ws, character, checkpoints, patrol_points)) = cells else {
            return false;
        };
        if restart {
            if let Some(state) = self.context.borrow().states.get(client as usize) {
                (self.host.write_session)(state);
            }
        }
        if (self.host.chat_exit)(client) {
            (self.host.enter_chat_all)(cs, client);
        }
        self.library.move_states.free(ms);
        self.library.goals.free_goal_state(gs);
        self.library.chat.free(cs as usize);
        self.library.weapons.free_state(ws as usize);
        self.library.characters.free(character as usize);
        crate::behavior::q3::ai_navigation::bot_free_waypoints(
            &mut self.context.borrow_mut(),
            checkpoints,
        );
        crate::behavior::q3::ai_navigation::bot_free_waypoints(
            &mut self.context.borrow_mut(),
            patrol_points,
        );
        if let Some(state) = self.context.borrow_mut().states.get_mut(client as usize) {
            state.clear();
        }
        let num_bots = self.context.borrow().num_bots;
        self.context.borrow_mut().num_bots = num_bots.wrapping_sub(1);
        true
    }

    /// `GameAi.shutdown` over the shared runtime.
    pub fn shutdown(&mut self, restart: bool) -> bool {
        if restart {
            let clients: Vec<i32> = {
                let context = self.context.borrow();
                (0..context.states.slot_count())
                    .filter(|index| context.states.get(*index).is_some_and(|state| state.inuse))
                    .map(|index| index as i32)
                    .collect()
            };
            for client in clients {
                self.shutdown_client(client, restart);
            }
        } else {
            let _ = self.library.shutdown();
        }
        true
    }
}

impl LifecycleHost for BotRuntime {
    fn mapname(&mut self) -> String {
        self.context
            .borrow()
            .cvars
            .get("mapname")
            .map(|cell| cell.value.clone())
            .unwrap_or_default()
    }

    fn load_map(&mut self, name: &str) {
        let _ = (self.host.load_map_name)(name);
    }

    fn free_waypoints(&mut self, first: Option<usize>) {
        crate::behavior::q3::ai_navigation::bot_free_waypoints(
            &mut self.context.borrow_mut(),
            first,
        );
    }
    fn reset_move_state(&mut self, ms: i32) {
        self.library.move_states.reset(ms);
    }

    fn reset_goal_state(&mut self, gs: i32) {
        self.library.goals.reset_goal_state(gs);
    }

    fn reset_weapon_state(&mut self, ws: i32) {
        self.library.weapons.reset_state(ws as usize);
    }

    fn reset_avoid_goals(&mut self, gs: i32) {
        self.library.goals.reset_avoid_goals(gs);
    }

    fn reset_avoid_reach(&mut self, ms: i32) {
        self.library.move_states.reset_avoid_reach(ms);
    }

    fn free_move_state(&mut self, ms: i32) {
        self.library.move_states.free(ms);
    }

    fn free_goal_state(&mut self, gs: i32) {
        self.library.goals.free_goal_state(gs);
    }

    fn free_chat(&mut self, cs: i32) {
        self.library.chat.free(cs as usize);
    }

    fn free_weapon_state(&mut self, ws: i32) {
        self.library.weapons.free_state(ws as usize);
    }

    fn free_character(&mut self, character: i32) {
        self.library.characters.free(character as usize);
    }

    fn write_session(&mut self, state: &crate::behavior::q3::ai_state::BotState) {
        (self.host.write_session)(state);
    }

    fn chat_exit(&mut self, client: i32) -> bool {
        (self.host.chat_exit)(client)
    }

    fn enter_chat_all(&mut self, cs: i32, client: i32) {
        (self.host.enter_chat_all)(cs, client);
    }

    fn library_shutdown(&mut self) {
        let _ = self.library.shutdown();
    }
}

impl crate::behavior::q3::ai_navigation::DeathmatchSetupHost for BotRuntime {
    fn cvar_integer(&self, name: &str) -> Option<i32> {
        self.context
            .borrow()
            .cvars
            .get(name)
            .map(|cell| cell.integer_value)
    }

    fn register_cvar(&self, _name: &str, _value: &str) {}

    fn level_goal(&self, _name: &str) -> Option<crate::behavior::q3::ai_state::BotGoalState> {
        None
    }

    fn missionpack(&self) -> bool {
        self.host.missionpack
    }

    fn bsp_model_max(&self) -> i32 {
        0
    }

    fn init_waypoints(&self, _context: &mut crate::behavior::q3::ai_context::GameAiContext) {}
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct CyclicRandom {
        counter: i64,
    }

    impl crate::behavior::library::weights::BotRandom for CyclicRandom {
        fn next_int(&mut self) -> i64 {
            self.counter = (self.counter + 1) % 32768;
            self.counter
        }
    }

    fn make_library() -> crate::behavior::q3::library::BotLibrary {
        let files_map: std::collections::HashMap<String, Vec<u8>> = vec![
            ("weapons.c".to_string(), Vec::new()),
            ("items.c".to_string(), Vec::new()),
            ("syn.c".to_string(), Vec::new()),
            ("rnd.c".to_string(), Vec::new()),
            ("match.c".to_string(), Vec::new()),
            ("rchat.c".to_string(), Vec::new()),
        ]
        .into_iter()
        .collect();
        let files: Rc<dyn Fn(&str) -> Option<Vec<u8>>> = Rc::new(move |path: &str| {
            files_map
                .iter()
                .find(|(k, _)| path == *k || path.ends_with(k.as_str()))
                .map(|(_, v)| v.clone())
        });
        let random: Rc<RefCell<dyn crate::behavior::library::weights::BotRandom>> =
            Rc::new(RefCell::new(CyclicRandom { counter: 0 }));
        let options = crate::behavior::q3::library::SourceBotLibraryOptions {
            files,
            random,
            debug: false,
            print: Rc::new(|_, _| {}),
            client_command: Rc::new(|_, _| {}),
            open_log: Rc::new(|_| Err("open fail".to_string())),
            resume_log: None,
        };
        crate::behavior::q3::library::BotLibrary::new(options)
    }

    fn host() -> RuntimeHost {
        RuntimeHost {
            print: Box::new(|_| {}),
            load_map_name: Box::new(|_| 0),
            read_session: Box::new(|_| {}),
            write_session: Box::new(|_| {}),
            chat_exit: Box::new(|_| false),
            enter_chat_all: Box::new(|_, _| {}),
            chat_test: Box::new(|_| {}),
            missionpack: false,
        }
    }

    #[test]
    fn setup_failure_paths() {
        let mut runtime = BotRuntime::new(make_library(), host());
        let settings = ClientSetupInput {
            character_file: "missing.txt".into(),
            skill: 1.0,
            team: "free".into(),
            restart: false,
        };
        assert!(!runtime.setup_client(3, &settings, false, false));
        let setup = runtime
            .context
            .borrow()
            .states
            .get(3)
            .expect("state")
            .setup
            .capture_save_state();
        assert_eq!(setup["kind"], "failed");
        assert_eq!(setup["stage"], "aas");
        assert!(!runtime.setup_client(3, &settings, true, false));
        let setup = runtime
            .context
            .borrow()
            .states
            .get(3)
            .expect("state")
            .setup
            .capture_save_state();
        assert_eq!(setup["kind"], "failed");
        assert_eq!(setup["stage"], "item-weights");
        assert_eq!(setup["errorCode"], 9);
    }

    #[test]
    fn lifecycle_over_runtime_context() {
        let mut runtime = BotRuntime::new(make_library(), host());
        // restart=true skips the host map load; deathmatch setup runs
        assert!(runtime.load_map(true));
        // shutdown over empty stores: restart loop is a no-op
        assert!(runtime.shutdown(true));
        assert!(runtime.shutdown(false));
        assert!(!runtime.shutdown_client(3, true));
    }
}

/// World probes for `botDeathmatchAI` (`bots/behavior/q3/ai-combat.ts`).
pub trait DeathmatchHost {
    fn userinfo(&self, client: i32) -> String;
    fn set_userinfo(&self, client: i32, userinfo: &str);
    fn persistant_hits(&self) -> i32;
    fn deathmatch_print(&self, text: &str);
}

/// `botDeathmatchAI` port. `host` carries the world/driver
/// probes the staged dispatch needs; the per-frame brain
/// dispatch (`runAiNode`) runs inside.
pub fn bot_deathmatch_ai<H>(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    host: &mut H,
) where
    H: DeathmatchHost
        + crate::behavior::q3::ai_combat::EventHost
        + crate::behavior::q3::ai_combat::SnapshotHost
        + crate::behavior::q3::ai_combat::PlayerStateHost
        + crate::behavior::q3::ai_navigation::MovementHost
        + crate::behavior::q3::ai_navigation::AlternativeRouteHost
        + crate::behavior::q3::ai_decision::LtgHost
        + crate::behavior::q3::ai_decision::DecisionHost,
{
    use crate::behavior::q3::ai_combat::{
        bot_check_air, bot_check_console_messages, bot_check_snapshot, bot_intermission,
        bot_is_observer, bot_set_teleport_time, bot_update_inventory,
    };
    use crate::behavior::q3::ai_decision::{
        ai_enter_seek_ltg, ai_enter_stand, bot_dump_node_switches, bot_reset_node_switches,
        run_ai_node,
    };
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::GT_TOURNAMENT;
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if state.setup_count > 0 {
        state.setup_count -= 1;
        if state.setup_count > 0 {
            return;
        }
        let gender = context
            .library
            .characters
            .string(state.character as usize, BotCharacteristic::GENDER as usize);
        let gender: String = gender.chars().take(143).collect();
        let mut prints: Vec<String> = vec![];
        let userinfo = crate::behavior::q3::catalog::info_set_value_for_key(
            &host
                .userinfo(state.client)
                .chars()
                .take(1023)
                .collect::<String>(),
            "sex",
            &gender,
            &mut prints,
        );
        for line in &prints {
            host.deathmatch_print(line);
        }
        host.set_userinfo(state.client, &userinfo);
        if !state.map_restart && context.game_type() != GT_TOURNAMENT {
            let team = state.settings.team.clone();
            let command: String = format!("team {team}").chars().take(143).collect();
            context
                .library
                .actions
                .command(state.client as usize, &command);
        }
        context.library.chat.set_gender(
            state.cs as usize,
            if gender.starts_with('m') {
                crate::behavior::library::chat::CHAT_MALE
            } else if gender.starts_with('f') {
                crate::behavior::library::chat::CHAT_FEMALE
            } else {
                crate::behavior::library::chat::CHAT_GENDERLESS
            },
        );
        let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 144);
        context.library.chat.set_name(
            state.cs as usize,
            &crate::behavior::library::chat::ChatTextSource::Text(&name),
            Some(state.client),
        );
        state.last_frame_health = crate::behavior::q3::ai_combat::bot_inventory_value(
            state,
            crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        );
        state.last_hit_count = host.persistant_hits();
        state.setup_count = 0;
        crate::behavior::q3::ai_navigation::bot_setup_alternative_route_goals(host, context);
    }
    state.flags &= !(crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32);
    if !bot_intermission(host, state) {
        bot_set_teleport_time(context, state, host);
        bot_update_inventory(context, state, host);
        bot_check_snapshot(context, state, host, host);
        bot_check_air(host, context, state);
    }
    bot_check_console_messages(context, state);
    if !bot_intermission(host, state) && !bot_is_observer(context, state) {
        crate::behavior::q3::ai_team::bot_team_ai_hosted(host, context, state);
    }
    if state.ai_node.is_none() {
        ai_enter_seek_ltg(
            &mut context.node_switches,
            host,
            state,
            "BotDeathmatchAI: no ai node",
        );
    }
    if !state.enter_game_chat && state.enter_game_time > f(context.time - 8.0) {
        if crate::behavior::q3::ai_chat::bot_chat_enter_game(context, state) {
            state.stand_time =
                f(context.time
                    + crate::behavior::q3::ai_chat::bot_chat_time(context, state) as f64);
            ai_enter_stand(
                &mut context.node_switches,
                host,
                state,
                "BotDeathmatchAI: chat enter game",
            );
        }
        state.enter_game_chat = true;
    }
    bot_reset_node_switches(context);
    let mut switches = 0i32;
    while switches < crate::behavior::q3::ai_definitions::MAX_NODESWITCHES as i32 {
        if run_ai_node(&mut context.node_switches, host, state) {
            break;
        }
        switches += 1;
    }
    if !state.inuse {
        return;
    }
    if switches >= crate::behavior::q3::ai_definitions::MAX_NODESWITCHES as i32 {
        context.library.goals.dump_goal_stack(state.gs);
        context.library.goals.dump_avoid_goals(state.gs);
        bot_dump_node_switches(context, state);
        let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 144);
        host.deathmatch_print(&quake_core::game_format::game_format(
            "^1Error: %s at %1.1f switched more than %d AI nodes\n",
            &[
                quake_core::game_format::GameFormatArgument::Text(name),
                quake_core::game_format::GameFormatArgument::Number(context.time),
                quake_core::game_format::GameFormatArgument::Number(
                    crate::behavior::q3::ai_definitions::MAX_NODESWITCHES as f64,
                ),
            ],
            144,
        ));
    }
    state.last_frame_health = crate::behavior::q3::ai_combat::bot_inventory_value(
        state,
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
    );
}

pub const CS_PLAYERS: usize = 544;
pub const CS_BOTINFO: usize = 25;

/// `botTestAAS` port.
pub fn bot_test_aas<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    origin: quake_contracts::math::Vec3,
) {
    context.cvar("bot_testsolid").update_from(None);
    context.cvar("bot_testclusters").update_from(None);
    if context.cvar("bot_testsolid").integer_value != 0 {
        if crate::behavior::q3::ai_navigation::bot_point_area_num(host, origin) != 0 {
            context.library.engine_print("\remtpy area");
        } else {
            context.library.engine_print("\r^1SOLID area");
        }
    } else if context.cvar("bot_testclusters").integer_value != 0 {
        let area = crate::behavior::q3::ai_navigation::bot_point_area_num(host, origin);
        if area == 0 {
            context
                .library
                .engine_print("\r^1Solid!                              ");
        } else {
            context
                .library
                .engine_print(&quake_core::game_format::game_format(
                    "\rarea %d, cluster %d       ",
                    &[
                        quake_core::game_format::GameFormatArgument::Number(area as f64),
                        quake_core::game_format::GameFormatArgument::Number(
                            host.area_cluster(area) as f64,
                        ),
                    ],
                    2048,
                ));
        }
    }
}

/// `botUpdateInfoConfigStrings` port.
pub fn bot_update_info_config_strings(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
) {
    use crate::behavior::q3::ai_orders::client_name;
    let max_clients: i32 = context.cvar("sv_maxclients").integer_value;
    for index in 0..max_clients.min(64) {
        let Some(state) = context.states.get(index as usize).cloned() else {
            continue;
        };
        if !state.inuse {
            continue;
        }
        let client = state.client;
        let raw = context
            .configstrings
            .get(&(CS_PLAYERS + index as usize))
            .cloned()
            .unwrap_or_default();
        let info: String = raw.chars().take(1023).collect();
        if info.is_empty()
            || crate::behavior::q3::ai_orders::info_value_for_key(&info, "n").is_empty()
        {
            continue;
        }
        let leader = if ascii_equal(&client_name(context, client, 256), &state.team_leader) {
            "L"
        } else {
            " "
        };
        let state_owned = state.clone();
        let carried = carrying(context, &state_owned, false);
        let action = action_description(context, &state_owned, true);
        let action: String = action.chars().take(255).collect();
        context.configstrings.insert(
            CS_BOTINFO + client as usize,
            format!("l\\{leader}\\c\\{carried}\\a\\{action}"),
        );
    }
}

#[cfg(test)]
mod frame_emission_tests {
    use super::*;

    struct FrameFixture {
        sent: Vec<(i32, crate::behavior::q3::ai_input::InputUserCommand)>,
        connected_all: bool,
        console: Vec<String>,
        exited: bool,
    }

    impl BotFrameHost for FrameFixture {
        fn check_bot_spawn(&mut self) {}
        fn connected(&self, _client: i32) -> bool {
            self.connected_all
        }
        fn navigation_ready(&self) -> bool {
            true
        }
        fn entity_observation(
            &self,
            _index: i32,
        ) -> Option<crate::behavior::q3::observations::BotEntityUpdate> {
            None
        }
        fn send_user_command(
            &mut self,
            client: i32,
            command: &crate::behavior::q3::ai_input::InputUserCommand,
        ) {
            self.sent.push((client, crate::behavior::q3::ai_input::InputUserCommand {
                server_time: command.server_time,
                buttons: command.buttons,
                weapon: command.weapon,
                angles: command.angles,
                forward_move: command.forward_move,
                right_move: command.right_move,
                up_move: command.up_move,
            }));
        }
        fn exit_level(&mut self) {
            self.exited = true;
        }
        fn insert_console_command(&mut self, command: &str) {
            self.console.push(command.to_string());
        }
    }

    fn two_bots() -> GameAi {
        let mut ai = GameAi::new();
        ai.initialize_library();
        for client in [0, 2] {
            let state = ai.context.states.acquire(client as usize);
            state.inuse = true;
            state.client = client;
            state.entity_num = client;
        }
        ai.context.num_bots = 2;
        ai
    }

    #[test]
    fn emit_connected_inputs_emits_per_bot() {
        let mut ai = two_bots();
        let mut host = FrameFixture {
            sent: Vec::new(),
            connected_all: true,
            console: Vec::new(),
            exited: false,
        };
        ai.emit_connected_inputs(&mut host, 1000, 50);
        assert_eq!(host.sent.len(), 2);
        let clients: Vec<i32> = host.sent.iter().map(|(client, _)| *client).collect();
        assert_eq!(clients, vec![0, 2]);
        assert!(host.sent.iter().all(|(_, cmd)| cmd.server_time == 1000));
        // Disconnected bots emit nothing.
        host.connected_all = false;
        host.sent.clear();
        ai.emit_connected_inputs(&mut host, 2000, 50);
        assert!(host.sent.is_empty());
    }

    #[test]
    fn capture_restore_roundtrip() {
        let mut ai = GameAi::new();
        ai.clock.local_time_ms = 123;
        ai.clock.botlib_residual_ms = 45;
        ai.clock.last_bot_think_time = 100;
        let saved = ai.capture_save_state();
        let mut fresh = GameAi::new();
        fresh.restore_save_state(&saved).unwrap();
        assert_eq!(fresh.clock.local_time_ms, 123);
        assert_eq!(fresh.clock.botlib_residual_ms, 45);
        assert_eq!(fresh.clock.last_bot_think_time, 100);
    }
}
