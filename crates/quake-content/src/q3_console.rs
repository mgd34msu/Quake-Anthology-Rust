// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client console commands. Generated from
//! `src/content/q3/presentation/console.ts` (common/mission/forwarded
//! command tables); do not edit by hand.

/// Console command table `COMMON_COMMANDS` (21 names).
pub const COMMON_COMMANDS: &[&str] = &[
    "testgun",
    "testmodel",
    "nextframe",
    "prevframe",
    "nextskin",
    "prevskin",
    "viewpos",
    "+scores",
    "-scores",
    "+zoom",
    "-zoom",
    "sizeup",
    "sizedown",
    "weapnext",
    "weapprev",
    "weapon",
    "tell_target",
    "tell_attacker",
    "vtell_target",
    "vtell_attacker",
    "tcmd",
];

/// Console command table `MISSION_COMMANDS` (24 names).
pub const MISSION_COMMANDS: &[&str] = &[
    "loadhud",
    "nextTeamMember",
    "prevTeamMember",
    "nextOrder",
    "confirmOrder",
    "denyOrder",
    "taskOffense",
    "taskDefense",
    "taskPatrol",
    "taskCamp",
    "taskFollow",
    "taskRetrieve",
    "taskEscort",
    "taskSuicide",
    "taskOwnFlag",
    "tauntKillInsult",
    "tauntPraise",
    "tauntTaunt",
    "tauntDeathInsult",
    "tauntGauntlet",
    "spWin",
    "spLose",
    "scoresDown",
    "scoresUp",
];

/// Console command table `FORWARDED_COMMANDS` (27 names).
pub const FORWARDED_COMMANDS: &[&str] = &[
    "kill",
    "say",
    "say_team",
    "tell",
    "vsay",
    "vsay_team",
    "vtell",
    "vtaunt",
    "vosay",
    "vosay_team",
    "votell",
    "give",
    "god",
    "notarget",
    "noclip",
    "team",
    "follow",
    "levelshot",
    "addbot",
    "setviewpos",
    "callvote",
    "vote",
    "callteamvote",
    "teamvote",
    "stats",
    "teamtask",
    "loaddefered",
];

/// Local command names for a product (common + missionpack + 2 orbit/deferred).
pub fn local_command_names(product: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = COMMON_COMMANDS.to_vec();
    if product == "missionpack" {
        out.extend_from_slice(MISSION_COMMANDS);
    }
    out.push("startOrbit");
    out.push("loaddeferred");
    out
}

/// All client console command names for a product.
pub fn client_command_names(product: &str) -> Vec<&'static str> {
    let mut out = local_command_names(product);
    out.extend_from_slice(FORWARDED_COMMANDS);
    out
}

/// `ClientConsoleCvar` in `src/content/q3/presentation/console.ts`: the
/// VM cvars the console runtime reads through `readVmCvar` — `cg_viewsize`
/// for size up/down, `cg_cameraOrbit` for the orbit toggle,
/// `cg_currentSelectedPlayer` for order gating. The string spellings are
/// the engine cvar names.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientConsoleCvar {
    cg_viewsize,
    cg_cameraOrbit,
    cg_currentSelectedPlayer,
}

impl ClientConsoleCvar {
    /// The engine cvar name (identical to the variant name).
    pub fn as_str(&self) -> &'static str {
        match self {
            ClientConsoleCvar::cg_viewsize => "cg_viewsize",
            ClientConsoleCvar::cg_cameraOrbit => "cg_cameraOrbit",
            ClientConsoleCvar::cg_currentSelectedPlayer => "cg_currentSelectedPlayer",
        }
    }

    /// Reverse of [`Self::as_str`]: the variant named by an engine cvar name.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.as_str() == symbol)
    }

    /// All members in `ClientConsoleCvar` declaration order.
    pub const ALL: &[ClientConsoleCvar] = &[
        ClientConsoleCvar::cg_viewsize,
        ClientConsoleCvar::cg_cameraOrbit,
        ClientConsoleCvar::cg_currentSelectedPlayer,
    ];
}

/// All client console command names for a product (TS `clientConsoleCommandNames`).
/// Same body as [`client_command_names`]; the TS name — `CG_Init` registers
/// names before collision and the command dispatch owner exist.
pub fn client_console_command_names(product: &str) -> Vec<&'static str> {
    client_command_names(product)
}

/// The available leg of TS `ClientConsoleHud` (`console.ts`). Mirrors the
/// TS available members; `loadMenus` / `scrollFeeder` run synchronously
/// here — asynchronous publication stays within the HUD owner's cgame
/// epoch behind the host seam (the weapon-registration host pattern).
/// The `UiCapturedMenu` identity stays host-side: `menu_scoreboard`
/// reports whether a scoreboard menu is captured (the
/// `MissionHud::menu_scoreboard` shape), and `scroll_feeder` scrolls it.
pub trait AvailableConsoleHud {
    fn reset_strings(&mut self);
    fn reset_menus(&mut self);
    fn load_menus(&mut self, path: &str);
    fn clear_scoreboard(&mut self);
    fn menu_scoreboard(&self) -> bool;
    fn scroll_feeder(&mut self, feeder: i32, down: bool);
}

/// `ClientConsoleHud` (`console.ts`): attached HUD service or the
/// unavailable reason.
pub enum ClientConsoleHud {
    Available(Box<dyn AvailableConsoleHud>),
    Unavailable { reason: String },
}

impl ClientConsoleHud {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// The unavailable reason, when the HUD is unavailable (`reason` field).
    pub fn reason(&self) -> Option<&str> {
        match self {
            ClientConsoleHud::Unavailable { reason } => Some(reason),
            ClientConsoleHud::Available(_) => None,
        }
    }

    /// `hud()` in `console.ts`: the live HUD or the exact unavailable error.
    pub fn require(&self) -> Result<&dyn AvailableConsoleHud, String> {
        match self {
            ClientConsoleHud::Available(hud) => Ok(hud.as_ref()),
            ClientConsoleHud::Unavailable { reason } => {
                Err(format!("Cgame HUD unavailable: {reason}"))
            }
        }
    }
}

/// The available leg of TS `ClientConsoleTeamOrders` (`console.ts`).
pub trait AvailableConsoleTeamOrders {
    fn select_next_player(&mut self);
    fn select_previous_player(&mut self);
    fn other_team_has_flag(&self) -> bool;
    fn your_team_has_flag(&self) -> bool;
}

/// `ClientConsoleTeamOrders` (`console.ts`): attached team-orders service
/// or the unavailable reason.
pub enum ClientConsoleTeamOrders {
    Available(Box<dyn AvailableConsoleTeamOrders>),
    Unavailable { reason: String },
}

impl ClientConsoleTeamOrders {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// The unavailable reason, when team orders are unavailable.
    pub fn reason(&self) -> Option<&str> {
        match self {
            ClientConsoleTeamOrders::Unavailable { reason } => Some(reason),
            ClientConsoleTeamOrders::Available(_) => None,
        }
    }

    /// `orders()` in `console.ts`: the live orders or the exact unavailable error.
    pub fn require(&self) -> Result<&dyn AvailableConsoleTeamOrders, String> {
        match self {
            ClientConsoleTeamOrders::Available(orders) => Ok(orders.as_ref()),
            ClientConsoleTeamOrders::Unavailable { reason } => {
                Err(format!("Cgame team orders unavailable: {reason}"))
            }
        }
    }
}

// --- Live layer: ClientConsoleRuntime ---
// Port of `ClientConsoleRuntime` in `src/content/q3/presentation/console.ts`
// (`CG_ConsoleCommand` dispatch + `CG_CrosshairPlayer` / `CG_LastAttacker`
// + score/order/task helpers). View / weapon / HUD / order side effects
// stay behind the host trait.

/// `ClientConsoleHost` seam (view + weapons + cvars + send channels).
pub trait ClientConsoleHost {
    fn cvar(&self, name: &str) -> Option<String>;
    fn set_cvar(&mut self, name: &str, value: &str);
    fn read_vm_int(&self, name: &str) -> i32;
    fn test_gun(&mut self, model: Option<&str>, frame: Option<f64>);
    fn test_model(&mut self, model: Option<&str>, frame: Option<f64>);
    fn add_command(&mut self, name: &str);
    fn next_model_frame(&mut self);
    fn previous_model_frame(&mut self);
    fn next_model_skin(&mut self);
    fn previous_model_skin(&mut self);
    fn zoom_down(&mut self);
    fn zoom_up(&mut self);
    fn clear_test_model(&mut self);
    fn next_weapon(&mut self);
    fn previous_weapon(&mut self);
    fn select_weapon(&mut self, weapon: i32);
    fn print(&mut self, text: &str);
    fn send_client_command(&mut self, text: &str);
    fn send_console_command(&mut self, text: &str);
    fn build_spectator_string(&mut self);
    fn select_next_player(&mut self);
    fn select_previous_player(&mut self);
    fn other_team_has_flag(&self) -> bool;
    fn your_team_has_flag(&self) -> bool;
    fn hud_available(&self) -> bool;
    fn hud_load_menus(&mut self, path: &str);
    fn hud_reset(&mut self);
    fn hud_clear_scoreboard(&mut self);
    fn hud_scroll_scoreboard(&mut self, down: bool);
    fn hud_scoreboard_showing(&self) -> bool;
    fn buffered_sound(&mut self, name: &str);
    fn center_print(&mut self, text: &str, y: i32);
    /// `clients.loadDeferredPlayers(entity => host.resetPlayerEntity(entity))`:
    /// drain the deferred client info and reset each player entity. Mirrors
    /// the scoreboard host seam (`q3_scoreboard.rs`).
    fn load_deferred_players(&mut self);
    /// `clients.reset` on console `dispose`.
    fn reset_clients(&mut self);
    /// `readVmCvar(name).numericValue` for `startOrbit`; the default derives
    /// the float from the int leg for hosts that only carry integer VM cvars.
    fn read_vm_float(&self, name: &str) -> f64 {
        self.read_vm_int(name) as f64
    }
    /// `ClientConsoleHud` unavailable `reason` for the `hud()` error.
    fn hud_unavailable_reason(&self) -> &str {
        "unavailable"
    }
    /// `hud.scrollFeeder(menu, feeder, down)` per feeder; the default routes
    /// through the whole-scoreboard scroll for hosts with a single leg.
    fn hud_scroll_feeder(&mut self, feeder: i32, down: bool) {
        let _ = feeder;
        self.hud_scroll_scoreboard(down);
    }
}

/// Folded, byte-string command key (`fold(sourceBytes(...))`).
pub fn fold_command(command: &str) -> String {
    command.to_ascii_lowercase()
}

/// `sourceBytes`: truncate at the first NUL and require source byte
/// characters (each char at most 255).
pub fn source_bytes(value: &str) -> Result<String, String> {
    let text = value.split('\0').next().unwrap_or("");
    for ch in text.chars() {
        if (ch as u32) > 255 {
            return Err("Console commands require source byte characters".to_string());
        }
    }
    Ok(text.to_string())
}

/// Host cvar value as `immediate()` sees it: byte string truncated to 1023.
fn cvar_bytes<H: ClientConsoleHost>(host: &H, name: &str) -> String {
    host.cvar(name)
        .map(|v| {
            source_bytes(&v)
                .unwrap_or_default()
                .chars()
                .take(1023)
                .collect()
        })
        .unwrap_or_default()
}

/// `gameAtoi` for console arguments.
pub fn console_atoi(text: &str) -> i32 {
    let mut value: i32 = 0;
    let mut seen = false;
    let mut negative = false;
    for ch in text.trim_start().chars() {
        if ch == '-' && !seen {
            negative = true;
            seen = true;
            continue;
        }
        if ch.is_ascii_digit() {
            seen = true;
            value = value
                .saturating_mul(10)
                .saturating_add(ch.to_digit(10).unwrap_or(0) as i32);
        } else if seen {
            break;
        }
    }
    if negative {
        -value
    } else {
        value
    }
}

/// `gameAtof` for console arguments.
pub fn console_atof(text: &str) -> f64 {
    let mut end = text.len();
    for (index, ch) in text.char_indices() {
        if !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+') && index > 0 {
            end = index;
            break;
        }
    }
    text[..end].parse::<f64>().unwrap_or(0.0)
}

/// `ClientConsoleRuntime` live state machine.
pub struct ClientConsoleRuntime {
    pub missionpack: bool,
    pub commands: Vec<String>,
    pub closed: bool,
    /// `cg.snap` presence for `nextOrder` / `lastAttacker` errors.
    pub snap_available: bool,
    /// `state.refdef.viewOrigin` (`viewpos`).
    pub view_origin: [f64; 3],
    /// `state.refdefViewAngles.y` (`viewpos`).
    pub view_yaw: f64,
    /// Static `cgs.gameType` (`taskOffense` voice choice).
    pub game_type: i32,
    pub time: i32,
    pub crosshair_client_num: i32,
    pub crosshair_client_time: i32,
    pub attacker_time: i32,
    pub attacker_persistant: i32,
    pub show_scores: bool,
    pub score_fade_time: i32,
    pub scores_request_time: i32,
    pub num_scores: i32,
    pub score_board_showing: bool,
    pub current_order: i32,
    pub order_pending: bool,
    pub order_time: i32,
    pub current_selected_player: i32,
    pub team_leader: bool,
    pub sorted_team_players: Vec<i32>,
    pub accept_leader: i32,
    pub accept_order_time: i32,
    pub accept_task: i32,
    pub snap_client_num: i32,
}

impl ClientConsoleRuntime {
    pub fn new(
        missionpack: bool,
        snap_available: bool,
        view_origin: [f64; 3],
        view_yaw: f64,
    ) -> Self {
        let product = if missionpack { "missionpack" } else { "baseq3" };
        Self {
            missionpack,
            commands: local_command_names(product)
                .into_iter()
                .map(str::to_string)
                .collect(),
            closed: false,
            snap_available,
            view_origin,
            view_yaw,
            game_type: crate::q3_def::GT_FFA,
            time: 0,
            crosshair_client_num: -1,
            crosshair_client_time: 0,
            attacker_time: 0,
            attacker_persistant: -1,
            show_scores: false,
            score_fade_time: 0,
            scores_request_time: 0,
            num_scores: 0,
            score_board_showing: false,
            current_order: 1,
            order_pending: false,
            order_time: 0,
            current_selected_player: 0,
            team_leader: false,
            sorted_team_players: Vec::new(),
            accept_leader: 0,
            accept_order_time: 0,
            accept_task: 0,
            snap_client_num: 0,
        }
    }

    fn open(&self) -> Result<(), String> {
        if self.closed {
            Err("Cgame console runtime is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// `initializeCommands` — publishes the product command set.
    pub fn initialize_commands<H: ClientConsoleHost>(&mut self, host: &mut H) {
        self.open().expect("console runtime is closed");
        let product = if self.missionpack {
            "missionpack"
        } else {
            "baseq3"
        };
        for name in client_command_names(product) {
            host.add_command(name);
        }
    }

    /// `dispose` — lifecycle teardown.
    pub fn dispose<H: ClientConsoleHost>(&mut self, host: &mut H) {
        self.closed = true;
        host.clear_test_model();
        host.reset_clients();
    }

    /// `handles` — folded membership in the local set.
    pub fn handles(&self, name: &str) -> Result<bool, String> {
        self.open()?;
        let key = fold_command(&source_bytes(name)?);
        Ok(self.commands.iter().any(|c| fold_command(c) == key))
    }

    /// `crosshairPlayer` — stale past 1000 ms.
    pub fn crosshair_player(&self) -> i32 {
        if self.time > self.crosshair_client_time.wrapping_add(1000) {
            -1
        } else {
            self.crosshair_client_num
        }
    }

    /// `lastAttacker` — `-1` before any attack.
    pub fn last_attacker(&self, snap_available: bool) -> Result<i32, String> {
        if self.attacker_time == 0 {
            return Ok(-1);
        }
        if !snap_available {
            return Err("CG_LastAttacker requires cg.snap".to_string());
        }
        Ok(self.attacker_persistant)
    }

    /// Score request edge (`scoresDown`).
    pub fn scores_down<H: ClientConsoleHost>(&mut self, host: &mut H) {
        if self.missionpack {
            host.build_spectator_string();
        }
        if self.scores_request_time.wrapping_add(2000) < self.time {
            self.scores_request_time = self.time;
            host.send_client_command("score");
            if !self.show_scores {
                self.show_scores = true;
                self.num_scores = 0;
            }
        } else {
            self.show_scores = true;
        }
    }

    /// Order rotation (`nextOrder`).
    pub fn next_order<H: ClientConsoleHost>(
        &mut self,
        host: &H,
        client_num: i32,
        snap_available: bool,
    ) -> Result<(), String> {
        if !snap_available {
            return Err("CG_NextOrder requires cg.snap".to_string());
        }
        let selected = host.read_vm_int("cg_currentSelectedPlayer");
        let gate = match self.sorted_team_players.get(selected as usize) {
            Some(gate) => *gate,
            None => {
                return Err(format!(
                    "Console source array index {} outside {}",
                    selected,
                    self.sorted_team_players.len()
                ));
            }
        };
        if !self.team_leader && gate != client_num {
            return Ok(());
        }
        if self.current_order < 7 {
            self.current_order = self.current_order.wrapping_add(1);
            if self.current_order == 5 && !host.other_team_has_flag() {
                self.current_order = self.current_order.wrapping_add(1);
            }
            if self.current_order == 6 && !host.your_team_has_flag() {
                self.current_order = self.current_order.wrapping_add(1);
            }
        } else {
            self.current_order = 1;
        }
        self.order_pending = true;
        self.order_time = self.time.wrapping_add(3000);
        Ok(())
    }

    /// Task voice + teamtask pair.
    pub fn team_task<H: ClientConsoleHost>(&mut self, host: &mut H, voice: &str, task: i32) {
        host.send_console_command(&format!("cmd vsay_team {}\n", voice));
        host.send_client_command(&format!("teamtask {}\n", task));
    }

    /// `execute` — validated dispatch entry. Returns `false` when the
    /// name is not handled locally (forwarded by the host).
    pub fn execute<H: ClientConsoleHost>(
        &mut self,
        host: &mut H,
        argv: &[String],
    ) -> Result<bool, String> {
        if argv.len() > 1024 {
            return Err("Console command exceeds MAX_STRING_TOKENS".to_string());
        }
        let owned: Vec<String> = argv
            .iter()
            .map(|a| source_bytes(a))
            .collect::<Result<_, _>>()?;
        if owned.iter().map(|v| v.chars().count() + 1).sum::<usize>() > 8192 + 1024 {
            return Err("Console command exceeds source token storage".to_string());
        }
        self.open()?;
        let name = fold_command(&Self::sized_arg(&owned, 0, 1024));
        if !self.handles(&name)? {
            return Ok(false);
        }
        match self.dispatch(host, &name, &owned) {
            Ok(()) => {
                self.open()?;
                Ok(true)
            }
            Err(error) => {
                if self.closed {
                    Err(error)
                } else {
                    // A failed command is reported and the console stays
                    // usable; dispose is for lifecycle teardown only.
                    host.print(&format!("Console command failed: {error}\n"));
                    Ok(true)
                }
            }
        }
    }

    fn arg(argv: &[String], index: usize) -> String {
        Self::sized_arg(argv, index, 1024)
    }

    /// `argument(argv, index, size)`: the token sliced to `size - 1`.
    fn sized_arg(argv: &[String], index: usize, size: usize) -> String {
        argv.get(index)
            .map(|v| v.chars().take(size.saturating_sub(1)).collect())
            .unwrap_or_default()
    }

    fn dispatch<H: ClientConsoleHost>(
        &mut self,
        host: &mut H,
        name: &str,
        argv: &[String],
    ) -> Result<(), String> {
        match name {
            "testgun" => {
                let model_arg = Self::arg(argv, 1);
                let model = if argv.len() < 2 {
                    None
                } else {
                    Some(model_arg.as_str())
                };
                let frame = if argv.len() == 3 {
                    Some(console_atof(&Self::arg(argv, 2)))
                } else {
                    None
                };
                host.test_gun(model, frame);
            }
            "testmodel" => {
                let model_arg = Self::arg(argv, 1);
                let model = if argv.len() < 2 {
                    None
                } else {
                    Some(model_arg.as_str())
                };
                let frame = if argv.len() == 3 {
                    Some(console_atof(&Self::arg(argv, 2)))
                } else {
                    None
                };
                host.test_model(model, frame);
            }
            "nextframe" => host.next_model_frame(),
            "prevframe" => host.previous_model_frame(),
            "nextskin" => host.next_model_skin(),
            "prevskin" => host.previous_model_skin(),
            "+zoom" => host.zoom_down(),
            "-zoom" => host.zoom_up(),
            "weapnext" => host.next_weapon(),
            "weapprev" => host.previous_weapon(),
            "weapon" => host.select_weapon(console_atoi(&Self::arg(argv, 1))),
            "viewpos" => host.print(&quake_core::game_format::game_format(
                "(%i %i %i) : %i\n",
                &[
                    quake_core::game_format::GameFormatArgument::Number(
                        quake_core::numeric::qvm_float_to_int(self.view_origin[0]) as f64,
                    ),
                    quake_core::game_format::GameFormatArgument::Number(
                        quake_core::numeric::qvm_float_to_int(self.view_origin[1]) as f64,
                    ),
                    quake_core::game_format::GameFormatArgument::Number(
                        quake_core::numeric::qvm_float_to_int(self.view_origin[2]) as f64,
                    ),
                    quake_core::game_format::GameFormatArgument::Number(
                        quake_core::numeric::qvm_float_to_int(self.view_yaw) as f64,
                    ),
                ],
                1024,
            )),
            "sizeup" | "sizedown" => {
                let delta = if name == "sizeup" { 10 } else { -10 };
                let next = host.read_vm_int("cg_viewsize").wrapping_add(delta);
                host.set_cvar("cg_viewsize", &next.to_string());
            }
            "+scores" => self.scores_down(host),
            "-scores" => {
                if self.show_scores {
                    self.show_scores = false;
                    self.score_fade_time = self.time;
                }
            }
            "tcmd" => {
                let target = self.crosshair_player();
                if target != 0 {
                    host.send_console_command(&format!(
                        "gc {} {}",
                        target,
                        console_atoi(&Self::sized_arg(argv, 1, 4))
                    ));
                }
            }
            "tell_target" | "tell_attacker" | "vtell_target" | "vtell_attacker" => {
                let target = if name.ends_with("target") {
                    self.crosshair_player()
                } else {
                    self.last_attacker(self.snap_available)?
                };
                if target == -1 {
                    return Ok(());
                }
                let args = argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                if args.len() >= 1024 {
                    return Err("Cmd_Args exceeds MAX_STRING_CHARS".to_string());
                }
                let verb = if name.starts_with('v') {
                    "vtell"
                } else {
                    "tell"
                };
                let text: String = format!(
                    "{} {} {}",
                    verb,
                    target,
                    args.chars().take(127).collect::<String>()
                )
                .chars()
                .take(127)
                .collect();
                host.send_client_command(&text);
            }
            "loaddeferred" => host.load_deferred_players(),
            "startorbit" => {
                if console_atoi(&cvar_bytes(host, "developer")) == 0 {
                    return Ok(());
                }
                if host.read_vm_float("cg_cameraOrbit") != 0.0 {
                    host.set_cvar("cg_cameraOrbit", "0");
                    host.set_cvar("cg_thirdPerson", "0");
                } else {
                    host.set_cvar("cg_cameraOrbit", "5");
                    host.set_cvar("cg_thirdPerson", "1");
                    host.set_cvar("cg_thirdPersonAngle", "0");
                    host.set_cvar("cg_thirdPersonRange", "100");
                }
            }
            "loadhud" => {
                if !host.hud_available() {
                    return Err(format!(
                        "Cgame HUD unavailable: {}",
                        host.hud_unavailable_reason()
                    ));
                }
                host.hud_reset();
                let path = cvar_bytes(host, "cg_hudFiles");
                host.hud_load_menus(if path.is_empty() { "ui/hud.txt" } else { &path });
                self.open()?;
                host.hud_clear_scoreboard();
            }
            "scoresdown" | "scoresup" => {
                if !host.hud_available() {
                    return Err(format!(
                        "Cgame HUD unavailable: {}",
                        host.hud_unavailable_reason()
                    ));
                }
                if self.score_board_showing {
                    for feeder in [11, 5, 6] {
                        host.hud_scroll_feeder(feeder, name == "scoresdown");
                    }
                }
            }
            "nextteammember" => host.select_next_player(),
            "prevteammember" => host.select_previous_player(),
            "nextorder" => {
                let client_num = self.snap_client_num;
                self.next_order(host, client_num, self.snap_available)?;
            }
            "confirmorder" | "denyorder" => {
                let yes = name == "confirmorder";
                host.send_console_command(&format!(
                    "cmd vtell {} {}\n",
                    self.accept_leader,
                    if yes { "yes" } else { "no" }
                ));
                host.send_console_command(if yes {
                    "+button5; wait; -button5"
                } else {
                    "+button6; wait; -button6"
                });
                if self.time < self.accept_order_time {
                    if yes {
                        host.send_client_command(&format!("teamtask {}\n", self.accept_task));
                    }
                    self.accept_order_time = 0;
                }
            }
            "taskoffense" => {
                let voice = if self.game_type == crate::q3_def::GT_CTF
                    || self.game_type == crate::q3_def::GT_1FCTF
                {
                    "ongetflag"
                } else {
                    "onoffense"
                };
                self.team_task(host, voice, 1);
            }
            "taskdefense" => self.team_task(host, "ondefense", 2),
            "taskpatrol" => self.team_task(host, "onpatrol", 3),
            "taskcamp" => self.team_task(host, "oncamp", 7),
            "taskfollow" => self.team_task(host, "onfollow", 4),
            "taskretrieve" => self.team_task(host, "onreturnflag", 5),
            "taskescort" => self.team_task(host, "onfollowcarrier", 6),
            "taskownflag" => host.send_console_command("cmd vsay_team ihaveflag\n"),
            "tasksuicide" => {
                let target = self.crosshair_player();
                if target != -1 {
                    host.send_client_command(&format!("tell {} suicide", target));
                }
            }
            "tauntkillinsult" => host.send_console_command("cmd vsay kill_insult\n"),
            "tauntpraise" => host.send_console_command("cmd vsay praise\n"),
            "taunttaunt" => host.send_console_command("cmd vtaunt\n"),
            "tauntdeathinsult" => host.send_console_command("cmd vsay death_insult\n"),
            "tauntgauntlet" => host.send_console_command("cmd vsay kill_guantlet\n"),
            "spwin" | "splose" => {
                host.set_cvar("cg_cameraOrbit", "2");
                host.set_cvar("cg_cameraOrbitDelay", "35");
                host.set_cvar("cg_thirdPerson", "1");
                host.set_cvar("cg_thirdPersonAngle", "0");
                host.set_cvar("cg_thirdPersonRange", "100");
                let win = name == "spwin";
                host.buffered_sound(if win { "winnerSound" } else { "loserSound" });
                host.center_print(if win { "YOU WIN!" } else { "YOU LOSE..." }, 144);
            }
            _ => {
                return Err(format!(
                    "Registered cgame console command has no handler: {name}"
                ))
            }
        }
        Ok(())
    }
}
