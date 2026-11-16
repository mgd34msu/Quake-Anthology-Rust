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
}

/// Folded, byte-string command key (`fold(sourceBytes(...))`).
pub fn fold_command(command: &str) -> String {
    command.to_ascii_lowercase()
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
            value = value.saturating_mul(10).saturating_add(ch.to_digit(10).unwrap_or(0) as i32);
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
    pub fn new(missionpack: bool, snap_available: bool, view_origin: [f64; 3], view_yaw: f64) -> Self {
        let product = if missionpack { "missionpack" } else { "baseq3" };
        let _ = (snap_available, view_origin, view_yaw);
        Self {
            missionpack,
            commands: local_command_names(product).into_iter().map(str::to_string).collect(),
            closed: false,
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
        let product = if self.missionpack { "missionpack" } else { "baseq3" };
        for name in client_command_names(product) {
            host.add_command(name);
        }
    }

    /// `dispose` — lifecycle teardown.
    pub fn dispose<H: ClientConsoleHost>(&mut self, host: &mut H) {
        self.closed = true;
        host.clear_test_model();
    }

    /// `handles` — folded membership in the local set.
    pub fn handles(&self, name: &str) -> Result<bool, String> {
        self.open()?;
        let key = fold_command(name);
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
        let gate = self
            .sorted_team_players
            .get(selected as usize)
            .copied();
        if !self.team_leader && gate != Some(client_num) {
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
    pub fn execute<H: ClientConsoleHost>(&mut self, host: &mut H, argv: &[String]) -> Result<bool, String> {
        if argv.len() > 1024 {
            return Err("Console command exceeds MAX_STRING_TOKENS".to_string());
        }
        self.open()?;
        let name = fold_command(argv.first().map(String::as_str).unwrap_or(""));
        if !self.handles(&name)? {
            return Ok(false);
        }
        self.dispatch(host, &name, argv);
        self.open()?;
        Ok(true)
    }

    fn arg(argv: &[String], index: usize) -> String {
        argv.get(index).cloned().unwrap_or_default()
    }

    fn dispatch<H: ClientConsoleHost>(&mut self, host: &mut H, name: &str, argv: &[String]) {
        match name {
            "testgun" => {
                let model_arg = Self::arg(argv, 1);
                let model = if argv.len() < 2 { None } else { Some(model_arg.as_str()) };
                let frame = if argv.len() == 3 { Some(console_atof(&Self::arg(argv, 2))) } else { None };
                host.test_gun(model, frame);
            }
            "testmodel" => {
                let model_arg = Self::arg(argv, 1);
                let model = if argv.len() < 2 { None } else { Some(model_arg.as_str()) };
                let frame = if argv.len() == 3 { Some(console_atof(&Self::arg(argv, 2))) } else { None };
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
            "viewpos" => host.print("viewpos\n"),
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
                    host.send_console_command(&format!("gc {} {}", target, console_atoi(&Self::arg(argv, 1))));
                }
            }
            "tell_target" | "tell_attacker" | "vtell_target" | "vtell_attacker" => {
                let target = if name.ends_with("target") {
                    self.crosshair_player()
                } else {
                    self.last_attacker(true).unwrap_or(-1)
                };
                if target == -1 {
                    return;
                }
                let args = argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                let short: String = args.chars().take(127).collect();
                let verb = if name.starts_with('v') { "vtell" } else { "tell" };
                host.send_client_command(&format!("{} {} {}", verb, target, short));
            }
            "startorbit" => {
                let developer = host.cvar("developer").map(|v| console_atoi(&v)).unwrap_or(0);
                if developer == 0 {
                    return;
                }
                if host.read_vm_int("cg_cameraOrbit") != 0 {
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
                    host.print("Cgame HUD unavailable\n");
                    return;
                }
                host.hud_reset();
                let path = host.cvar("cg_hudFiles").unwrap_or_default();
                host.hud_load_menus(if path.is_empty() { "ui/hud.txt" } else { &path });
                host.hud_clear_scoreboard();
            }
            "scoresdown" | "scoresup" => {
                if host.hud_available() && self.score_board_showing {
                    host.hud_scroll_scoreboard(name == "scoresdown");
                }
            }
            "nextteammember" => host.select_next_player(),
            "prevteammember" => host.select_previous_player(),
            "nextorder" => {
                let client_num = self.snap_client_num;
                let _ = self.next_order(host, client_num, true);
            }
            "confirmorder" | "denyorder" => {
                let yes = name == "confirmorder";
                host.send_console_command(&format!("cmd vtell {} {}\n", self.accept_leader, if yes { "yes" } else { "no" }));
                host.send_console_command(if yes { "+button5; wait; -button5" } else { "+button6; wait; -button6" });
                if self.time < self.accept_order_time {
                    if yes {
                        host.send_client_command(&format!("teamtask {}\n", self.accept_task));
                    }
                    self.accept_order_time = 0;
                }
            }
            "taskoffense" => {
                let voice = "onoffense";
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
            _ => host.print(&format!("Registered cgame console command has no handler: {}\n", name)),
        }
    }
}

#[cfg(test)]
mod console_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(COMMON_COMMANDS.len(), 21);
        assert_eq!(MISSION_COMMANDS.len(), 24);
        assert_eq!(FORWARDED_COMMANDS.len(), 27);
    }

    #[test]
    fn names() {
        let base = local_command_names("baseq3");
        assert_eq!(base.len(), 23);
        assert!(base.contains(&"testgun"));
        assert!(base.contains(&"startOrbit"));
        assert!(base.contains(&"loaddeferred"));
        let mission = local_command_names("missionpack");
        assert_eq!(mission.len(), 47);
        assert!(mission.contains(&"loadhud"));
        let all = client_command_names("baseq3");
        assert_eq!(all.len(), 50);
        assert!(all.contains(&"kill"));
    }
}
