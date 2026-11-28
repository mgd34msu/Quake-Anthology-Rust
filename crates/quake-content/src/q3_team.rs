// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 team arena kernels. Pure core of
//! `src/content/q3/team-arena/team.ts` (flag status, team sounds, team
//! helpers). Entity wiring stays host-bound.

/// Flag status.
pub const AT_BASE: i32 = 0;
pub const TAKEN: i32 = 1;
pub const TAKEN_RED: i32 = 2;
pub const TAKEN_BLUE: i32 = 3;
pub const DROPPED: i32 = 4;
/// Global team sounds.
pub const RED_CAPTURE: i32 = 0;
pub const BLUE_CAPTURE: i32 = 1;
pub const RED_RETURN: i32 = 2;
pub const BLUE_RETURN: i32 = 3;
pub const RED_TAKEN: i32 = 4;
pub const BLUE_TAKEN: i32 = 5;
pub const RED_OBELISK_ATTACKED: i32 = 6;
pub const BLUE_OBELISK_ATTACKED: i32 = 7;
pub const RED_SCORED: i32 = 8;
pub const BLUE_SCORED: i32 = 9;
pub const RED_TOOK_LEAD: i32 = 10;
pub const BLUE_TOOK_LEAD: i32 = 11;
pub const TIED: i32 = 12;
pub const KAMIKAZE: i32 = 13;
/// Team identifiers (from q3_definitions).
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

/// Other team: red <-> blue, anything else unchanged.
pub fn other_team(team: i32) -> i32 {
    if team == TEAM_RED {
        TEAM_BLUE
    } else if team == TEAM_BLUE {
        TEAM_RED
    } else {
        team
    }
}

/// Team display name.
pub fn team_name(team: i32) -> &'static str {
    if team == TEAM_RED {
        "RED"
    } else if team == TEAM_BLUE {
        "BLUE"
    } else if team == TEAM_SPECTATOR {
        "SPECTATOR"
    } else {
        "FREE"
    }
}

/// Other team name.
pub fn other_team_name(team: i32) -> &'static str {
    team_name(other_team(team))
}

/// Same-team check at team gametypes (GT_TEAM and up).
pub const GT_TEAM: i32 = 3;
pub fn on_same_team(game_type: i32, connected: bool, first_team: i32, second_team: i32) -> bool {
    connected && game_type >= GT_TEAM && first_team == second_team
}

/// `spawnTeamPoint` in `team.ts`: intentionally empty native spawn
/// handler for `team_CTF_redplayer` / `team_CTF_blueplayer` /
/// `team_CTF_redspawn` / `team_CTF_bluespawn` (registered in
/// `createQ3SpawnHandlers` in `map-spawns.ts`; spawn selectors consume
/// the entity's unchanged map fields later). The host loop dispatches
/// `SpawnHandlerKind::TeamPoint` to this no-op; world linking stays outside.
pub fn spawn_team_point(_entity: &mut crate::game_state::GameEntity) {}

// --- Live layer: TeamRuntime flag/obelisk state machine ---
// Port of `TeamRuntime`, `TeamGameState`, `addTeamScore`/`setFlagStatus`
// in `src/content/q3/team-arena/team.ts`. World trace/link stays behind `TeamHost`.

/// `TeamGameState` in `team.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamGameState {
    pub last_flag_capture: i32,
    pub last_capture_team: i32,
    pub red_status: i32,
    pub blue_status: i32,
    pub flag_status: i32,
    pub red_taken_time: i32,
    pub blue_taken_time: i32,
    pub red_obelisk_attacked_time: i32,
    pub blue_obelisk_attacked_time: i32,
}

impl Default for TeamGameState {
    fn default() -> Self {
        Self {
            last_flag_capture: 0,
            last_capture_team: 0,
            red_status: AT_BASE,
            blue_status: AT_BASE,
            flag_status: AT_BASE,
            red_taken_time: 0,
            blue_taken_time: 0,
            red_obelisk_attacked_time: 0,
            blue_obelisk_attacked_time: 0,
        }
    }
}

/// Host seam (configstring + score writes + time). The first four methods
/// are the scalar core; the rest are the `TeamServices` execution surface
/// in `team.ts`, staged over `EntityPool` slots.
pub trait TeamHost {
    fn game_type(&self) -> i32;
    fn time(&self) -> i32;
    fn set_configstring(&mut self, index: i32, value: String);
    /// Add a global team sound event at origin (host world).
    fn emit_team_sound(&mut self, origin: [f64; 3], sound: i32);
    // --- execution surface (`TeamServices` / `TeamHost` in `team.ts`) ---
    fn missionpack(&self) -> bool;
    fn map_start_time(&self) -> i32;
    fn team_score(&self, team: i32) -> i32;
    fn set_team_score(&mut self, team: i32, value: i32);
    fn sorted_clients(&self) -> &[i32];
    fn location_head(&self) -> Option<usize>;
    fn send_server_command(&mut self, client_num: i32, text: String);
    fn warn(&mut self, text: String);
    /// `addScore(player, origin, score)` (score-plum + PERS_SCORE host).
    fn add_score(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        slot: usize,
        origin: [f64; 3],
        score: i32,
    );
    fn calculate_ranks(&mut self, pool: &mut crate::game_state::EntityPool);
    fn respawn_item(&mut self, pool: &mut crate::game_state::EntityPool, slot: usize);
    fn in_pvs(&self, first: [f64; 3], second: [f64; 3]) -> bool;
    /// Missionpack obelisk settings; baseq3 hosts error like
    /// `obeliskSettings()` in `team.ts`.
    fn obelisk_settings(&self) -> Result<ObeliskSettings, String>;
    /// Rankings hooks (`pool.rankings.capture` / `pickupPowerup`).
    fn rankings_capture(&mut self, slot: usize);
    fn rankings_pickup_powerup(&mut self, slot: usize, powerup: i32);
    /// `spawnObelisk` ground trace: landing point, or `None` when the
    /// raised origin starts solid.
    fn obelisk_ground(&self, origin: [f64; 3]) -> Option<[f64; 3]>;
}

/// `TeamRuntime` state machine.
#[derive(Clone, Debug)]
pub struct TeamRuntime {
    pub state: TeamGameState,
    pub neutral_obelisk_slot: Option<usize>,
    pub last_team_location_time: i32,
    /// Last capture player (for assist windows, host-resident).
    pub last_capturer: Option<i32>,
}

impl Default for TeamRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamRuntime {
    pub fn new() -> Self {
        Self {
            state: TeamGameState::default(),
            neutral_obelisk_slot: None,
            last_team_location_time: 0,
            last_capturer: None,
        }
    }

    /// `initGame`: CTF starts at -1 (transient NUL), 1FCTF neutral -1.
    pub fn init_game(&mut self, game_type: i32, missionpack: bool) {
        self.state = TeamGameState::default();
        self.neutral_obelisk_slot = None;
        if game_type == crate::q3_team_scoring::GT_CTF {
            self.state.red_status = -1;
            self.state.blue_status = -1;
            self.set_flag_status_pub(TEAM_RED, AT_BASE, game_type);
            self.set_flag_status_pub(TEAM_BLUE, AT_BASE, game_type);
        } else if missionpack && game_type == crate::q3_team_scoring::GT_1FCTF {
            self.state.flag_status = -1;
            self.set_flag_status_pub(0, AT_BASE, game_type);
        }
    }

    fn set_flag_status_pub(&mut self, team: i32, status: i32, game_type: i32) {
        let slot = match team {
            TEAM_RED => &mut self.state.red_status,
            TEAM_BLUE => &mut self.state.blue_status,
            0 => &mut self.state.flag_status,
            _ => return,
        };
        if *slot == status {
            return;
        }
        *slot = status;
        let _ = game_type; // host publishes via configstring; runtime exposes the value
    }

    /// `ctfStatus` remap helper (also in `q3_team_scoring`).
    pub fn ctf_status_char(status: i32) -> char {
        match status {
            -1 => '\0',
            AT_BASE => '0',
            TAKEN => '1',
            TAKEN_RED | TAKEN_BLUE => '*',
            DROPPED => '2',
            _ => '\0',
        }
    }

    /// Configstring 23 value for CTF (two chars) or 1FCTF (one digit).
    pub fn flag_configstring(&self, game_type: i32) -> String {
        if game_type == crate::q3_team_scoring::GT_CTF {
            let r = Self::ctf_status_char(self.state.red_status);
            let b = Self::ctf_status_char(self.state.blue_status);
            let mut s = String::new();
            if r != '\0' {
                s.push(r);
            }
            if b != '\0' {
                s.push(b);
            }
            s
        } else {
            self.state.flag_status.to_string()
        }
    }

    /// `addTeamScore`: sound decision before increment (pure).
    pub fn team_score_sound(red: i32, blue: i32, team_red: bool, score: i32) -> i32 {
        crate::q3_team_scoring::score_sound(red, blue, team_red, score)
    }

    /// Award window check (2000 ms).
    pub fn award_time(time: i32) -> i32 {
        crate::q3_team_scoring::award_time(time)
    }

    /// Flag sound debounce: within 10000 ms of last flag sound.
    pub fn flag_sound_due(last_taken_time: i32, time: i32) -> bool {
        time.wrapping_sub(last_taken_time) >= 10000
    }

    /// Record a capture (updates `last_flag_capture` + status).
    pub fn on_capture(&mut self, team: i32, time: i32) {
        let s = match team {
            TEAM_RED => {
                self.state.red_status = AT_BASE;
                self.state.red_taken_time = 0;
                RED_SCORED
            }
            TEAM_BLUE => {
                self.state.blue_status = AT_BASE;
                self.state.blue_taken_time = 0;
                BLUE_SCORED
            }
            _ => return,
        };
        self.state.last_flag_capture = time;
        self.state.last_capture_team = team;
        let _ = s;
    }

    /// Record a flag take.
    pub fn on_taken(&mut self, team: i32, time: i32) {
        match team {
            TEAM_RED => {
                self.state.red_status = TAKEN;
                self.state.red_taken_time = time;
            }
            TEAM_BLUE => {
                self.state.blue_status = TAKEN;
                self.state.blue_taken_time = time;
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Live layer: save codec + printMessage / addTeamScore / setFlagStatus /
// obelisk wiring. Ports `src/content/q3/team-arena/team.ts` (`TeamRuntime`)
// `captureSaveState` / `restoreSaveState` / `printMessage` /
// `addTeamScore` / `setFlagStatus` / `checkObeliskAttack` / obelisk
// regen/die/touch/pain over the `TeamRuntime` state above.
// ---------------------------------------------------------------------------

/// Save slice (`captureSaveState` return).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamSaveState {
    pub last_flag_capture: i32,
    pub last_capture_team: i32,
    pub red_status: i32,
    pub blue_status: i32,
    pub flag_status: i32,
    pub red_taken_time: i32,
    pub blue_taken_time: i32,
    pub red_obelisk_attacked_time: i32,
    pub blue_obelisk_attacked_time: i32,
    pub neutral_obelisk_slot: Option<usize>,
    pub last_team_location_time: i32,
}

/// Obelisk settings (see `ObeliskSettings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObeliskSettings {
    pub health: i32,
    pub regen_period_seconds: i32,
    pub regen_amount: i32,
    pub respawn_delay_seconds: i32,
}

pub fn default_obelisk_settings() -> ObeliskSettings {
    ObeliskSettings {
        health: 2500,
        regen_period_seconds: 1,
        regen_amount: 15,
        respawn_delay_seconds: 10,
    }
}

/// `printMessage` in `team.ts`: NUL cut, quote swap, 1024 cap, then `print "..."`.
pub fn format_print_message(text: &str) -> Result<String, String> {
    let message = crate::q3_team_scoring::print_message(text);
    if message.len() > 1024 {
        return Err("PrintMsg overrun".to_string());
    }
    Ok(format!("print \"{message}\""))
}

/// `setFlagStatus` configstring value (CS 23): CTF `ctfStatus(red)+ctfStatus(blue)`,
/// else the neutral digit.
pub fn flag_status_value(red: i32, blue: i32, flag: i32, game_type: i32) -> String {
    if game_type == crate::q3_team_scoring::GT_CTF {
        let mut s = String::new();
        let r = crate::q3_team_scoring::ctf_status(red);
        let b = crate::q3_team_scoring::ctf_status(blue);
        if r != '\0' {
            s.push(r);
        }
        if b != '\0' {
            s.push(b);
        }
        let nul = s.find('\0').unwrap_or(s.len());
        s[..nul].to_string()
    } else {
        flag.to_string()
    }
}

impl TeamRuntime {
    /// `captureSaveState`.
    pub fn capture_save_state(&self) -> TeamSaveState {
        TeamSaveState {
            last_flag_capture: self.state.last_flag_capture,
            last_capture_team: self.state.last_capture_team,
            red_status: self.state.red_status,
            blue_status: self.state.blue_status,
            flag_status: self.state.flag_status,
            red_taken_time: self.state.red_taken_time,
            blue_taken_time: self.state.blue_taken_time,
            red_obelisk_attacked_time: self.state.red_obelisk_attacked_time,
            blue_obelisk_attacked_time: self.state.blue_obelisk_attacked_time,
            neutral_obelisk_slot: self.neutral_obelisk_slot,
            last_team_location_time: self.last_team_location_time,
        }
    }

    /// `restoreSaveState`.
    pub fn restore_save_state(&mut self, saved: TeamSaveState) {
        self.state.last_flag_capture = saved.last_flag_capture;
        self.state.last_capture_team = saved.last_capture_team;
        self.state.red_status = saved.red_status;
        self.state.blue_status = saved.blue_status;
        self.state.flag_status = saved.flag_status;
        self.state.red_taken_time = saved.red_taken_time;
        self.state.blue_taken_time = saved.blue_taken_time;
        self.state.red_obelisk_attacked_time = saved.red_obelisk_attacked_time;
        self.state.blue_obelisk_attacked_time = saved.blue_obelisk_attacked_time;
        self.neutral_obelisk_slot = saved.neutral_obelisk_slot;
        self.last_team_location_time = saved.last_team_location_time;
    }

    /// `printMessage` descriptor: the server-command line for `text`.
    pub fn print_message(&self, text: &str) -> Result<String, String> {
        format_print_message(text)
    }

    /// `addTeamScore` sound decision before increment (pure over scores).
    pub fn add_team_score_sound(&self, red: i32, blue: i32, team: i32, score: i32) -> i32 {
        if team == TEAM_RED {
            crate::q3_team_scoring::score_sound(red, blue, true, score)
        } else {
            crate::q3_team_scoring::score_sound(red, blue, false, score)
        }
    }

    /// `setFlagStatus` public step: update one slot and return the value to
    /// publish on CS 23 (caller writes the configstring).
    pub fn set_flag_status(&mut self, team: i32, status: i32, game_type: i32) -> Option<String> {
        let key = match team {
            TEAM_RED => 0,
            TEAM_BLUE => 1,
            0 => 2,
            _ => return None,
        };
        let slot = match key {
            0 => &mut self.state.red_status,
            1 => &mut self.state.blue_status,
            _ => &mut self.state.flag_status,
        };
        if *slot == status {
            return None;
        }
        *slot = status;
        Some(flag_status_value(
            self.state.red_status,
            self.state.blue_status,
            self.state.flag_status,
            game_type,
        ))
    }

    /// `flagSound` gate (`takeFlagSound` debounce): within 10000 ms of the
    /// last taken time the sound is suppressed.
    pub fn flag_sound_gate(&self, team: i32, time: i32) -> bool {
        if team == TEAM_RED {
            let taken = self.state.blue_taken_time;
            !(self.state.blue_status != AT_BASE && time.wrapping_sub(taken) < 10000)
        } else if team == TEAM_BLUE {
            let taken = self.state.red_taken_time;
            !(self.state.red_status != AT_BASE && time.wrapping_sub(taken) < 10000)
        } else {
            true
        }
    }

    /// Obelisk wiring: `checkObeliskAttack` pure gate.
    /// Returns `true` when the attack is a same-team suicide (no sound).
    pub fn check_obelisk_attack(
        &mut self,
        obelisk_team: i32,
        attacker_team: i32,
        time: i32,
    ) -> bool {
        if obelisk_team == attacker_team {
            return true;
        }
        let is_red = obelisk_team == TEAM_RED;
        let is_blue = obelisk_team == TEAM_BLUE;
        if !is_red && !is_blue {
            return false;
        }
        let window_ok = if is_red {
            self.state.red_obelisk_attacked_time < time.wrapping_sub(20000)
        } else {
            self.state.blue_obelisk_attacked_time < time.wrapping_sub(20000)
        };
        if window_ok {
            if is_red {
                self.state.red_obelisk_attacked_time = time;
            } else {
                self.state.blue_obelisk_attacked_time = time;
            }
        }
        false
    }

    /// Obelisk regen health step: `min(health + regen, settings.health)`.
    pub fn obelisk_regen_health(&self, health: i32, settings: &ObeliskSettings) -> i32 {
        if health >= settings.health {
            return health;
        }
        (health + settings.regen_amount).min(settings.health)
    }

    /// Obelisk model index from health: `trunc(health * 255 / health_max)`.
    pub fn obelisk_model_index(&self, health: i32, settings: &ObeliskSettings) -> i32 {
        if settings.health == 0 {
            return 0;
        }
        (health * 255) / settings.health
    }

    /// Obelisk pain damage: `max(1, trunc(amount / 10))`.
    pub fn obelisk_pain_damage(&self, amount: i32) -> i32 {
        (amount / 10).max(1)
    }

    /// Obelisk die / respawn schedules are pure time adds.
    pub fn obelisk_regen_time(&self, time: i32, settings: &ObeliskSettings) -> i32 {
        time.wrapping_add(settings.regen_period_seconds.wrapping_mul(1000))
    }

    pub fn obelisk_respawn_time(&self, time: i32, settings: &ObeliskSettings) -> i32 {
        time.wrapping_add(settings.respawn_delay_seconds.wrapping_mul(1000))
    }
}

// ---------------------------------------------------------------------------
// Execution layer: `TeamRuntime` printMessage/addTeamScore/setFlagStatus/
// obelisk wiring over `EntityPool`. Ports the live bodies of `TeamRuntime`
// in `src/content/q3/team-arena/team.ts`. `GameEntity` has no
// `s.modelindex(2)`/`s.frame`/`s.eType`/`r.svFlags`/`r.contents` storage,
// so obelisk model staging is returned as `ObeliskStage` for the host and
// the BROADCAST sv-flag stays host-bound (noted inline).
// ---------------------------------------------------------------------------

fn team_v3(p: [f64; 3]) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: p[0] as f32,
        y: p[1] as f32,
        z: p[2] as f32,
    }
}

fn team_origin(entity: &crate::game_state::GameEntity) -> [f64; 3] {
    [
        entity.origin.x as f64,
        entity.origin.y as f64,
        entity.origin.z as f64,
    ]
}

fn team_is_client(pool: &crate::game_state::EntityPool, slot: usize) -> bool {
    slot < crate::game_state::MAX_CLIENTS && slot < pool.clients.len()
}

/// `clientOf` in `team.ts`.
fn team_client_of(pool: &crate::game_state::EntityPool, slot: usize) -> Result<(), String> {
    if team_is_client(pool, slot) {
        Ok(())
    } else {
        Err("Team player operation requires a client".to_string())
    }
}

/// `flagTeam` in `team.ts` (item-less entities throw in TS).
fn team_flag_team(
    pool: &crate::game_state::EntityPool,
    slot: usize,
) -> Result<Option<i32>, String> {
    let item = pool
        .entities
        .get(slot)
        .and_then(|entity| entity.item)
        .ok_or_else(|| "Team item operation requires an item".to_string())?;
    Ok(crate::q3_team_scoring::flag_team_for_powerup(item.tag))
}

/// `findEntity` classname scan: first slot after `after`.
fn team_find_classname(
    pool: &crate::game_state::EntityPool,
    after: Option<usize>,
    classname: &str,
) -> Option<usize> {
    let start = after.map(|slot| slot + 1).unwrap_or(0);
    pool.entities
        .iter()
        .enumerate()
        .skip(start)
        .find(|(_, e)| e.classname.as_deref() == Some(classname))
        .map(|(slot, _)| slot)
}

fn team_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Obelisk model staging (`s.modelindex`/`s.modelindex2`/`s.frame` on
/// the model entity) returned for the host, which owns that storage.
/// `-1` leaves a field untouched; `event` 0 queues nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObeliskStage {
    pub model_slot: usize,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub frame: i32,
    pub event: i32,
}

/// Host-loop dispatch result for the team spawn families
/// (`SpawnHandlerKind::TeamPoint` / `ObeliskRed` / `ObeliskBlue` /
/// `ObeliskNeutral` from `q3_map_spawns`). The four `team_CTF_*`
/// classnames route to `spawnTeamPoint` in `createQ3SpawnHandlers`
/// (`map-spawns.ts`); the three missionpack obelisk classnames
/// route to `spawnTeamObelisk` / `spawnNeutralObelisk` (`team.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamSpawnOutcome {
    /// `SpawnHandlerKind::TeamPoint`: empty native spawn ran and the
    /// entity linked (cf. `spawn_team_point`, whose linking stays
    /// outside the free function itself).
    TeamPoint,
    /// Obelisk spawn staged for the host (`None` when the model was
    /// freed at an excluded gametype, as in `spawnTeamObelisk` /
    /// `spawnNeutralObelisk`).
    Obelisk(Option<ObeliskStage>),
    /// Not a team-family spawn; the host loop routes it elsewhere.
    Other,
}

impl TeamRuntime {
    /// `initGame` execution: reset state, then publish the initial flag
    /// status on CS 23 (through the transient -1, as in TS).
    pub fn init_game_exec(&mut self, host: &mut impl TeamHost) {
        self.state = TeamGameState::default();
        self.neutral_obelisk_slot = None;
        if host.game_type() == crate::q3_team_scoring::GT_CTF {
            self.state.red_status = -1;
            self.state.blue_status = -1;
            self.set_flag_status_exec(host, TEAM_RED, AT_BASE);
            self.set_flag_status_exec(host, TEAM_BLUE, AT_BASE);
        } else if host.missionpack() && host.game_type() == crate::q3_team_scoring::GT_1FCTF {
            self.state.flag_status = -1;
            self.set_flag_status_exec(host, 0, AT_BASE);
        }
    }

    /// `printMessage` execution: sanitize (NUL cut, quote swap, 1024 cap
    /// as an error, no truncation) and send `print "..."` to one client
    /// slot or broadcast (-1).
    pub fn print_message_exec(
        &self,
        host: &mut impl TeamHost,
        slot: Option<usize>,
        text: &str,
    ) -> Result<(), String> {
        let end = text.find('\0').unwrap_or(text.len());
        let message: String = text[..end]
            .chars()
            .map(|c| if c == '"' { '\'' } else { c })
            .collect();
        if message.chars().count() > 1024 {
            return Err("PrintMsg overrun".to_string());
        }
        host.send_server_command(
            slot.map(|slot| slot as i32).unwrap_or(-1),
            format!("print \"{message}\""),
        );
        Ok(())
    }

    /// `addTeamScore` execution over `EntityPool`: broadcast temp entity
    /// (`EV_GLOBAL_TEAM_SOUND` + decided sound parm), then increment the
    /// shared team score. Returns the temp-entity slot. The
    /// `BROADCAST` sv-flag has no `GameEntity` storage (host-bound).
    pub fn add_team_score_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        origin: [f64; 3],
        team: i32,
        score: i32,
    ) -> usize {
        let slot = pool.temp_entity(
            host.map_start_time(),
            host.time() as i64,
            team_v3(origin),
            crate::q3_team_scoring::EV_GLOBAL_TEAM_SOUND,
        );
        let red = host.team_score(TEAM_RED);
        let blue = host.team_score(TEAM_BLUE);
        let sound = crate::q3_team_scoring::score_sound(red, blue, team == TEAM_RED, score);
        pool.entities[slot].event_parm = sound;
        host.set_team_score(team, host.team_score(team).wrapping_add(score));
        slot
    }

    /// `setFlagStatus` execution: update the slot and publish CS 23
    /// (CTF two-char remap truncated at the transient NUL, else the
    /// neutral digit). No-op when unchanged.
    pub fn set_flag_status_exec(&mut self, host: &mut impl TeamHost, team: i32, status: i32) {
        let slot = match team {
            TEAM_RED => &mut self.state.red_status,
            TEAM_BLUE => &mut self.state.blue_status,
            0 => &mut self.state.flag_status,
            _ => return,
        };
        if *slot == status {
            return;
        }
        *slot = status;
        let value = flag_status_value(
            self.state.red_status,
            self.state.blue_status,
            self.state.flag_status,
            host.game_type(),
        );
        host.set_configstring(crate::q3_team_scoring::CS_FLAGSTATUS, value);
    }

    /// `checkDroppedItem` over `EntityPool`.
    pub fn check_dropped_item_exec(
        &mut self,
        pool: &crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
    ) -> Result<(), String> {
        if let Some(team) = team_flag_team(pool, slot)? {
            self.set_flag_status_exec(host, team, DROPPED);
        }
        Ok(())
    }

    /// `forceGesture` over `EntityPool`: `FORCE_GESTURE` on every in-use
    /// client entity of `team`.
    pub fn force_gesture_exec(&mut self, pool: &mut crate::game_state::EntityPool, team: i32) {
        for index in 0..crate::game_state::MAX_CLIENTS {
            if pool.entities[index].inuse && pool.clients[index].sess.session_team == team {
                pool.entities[index].flags |= crate::game_state::GameFlags::FORCE_GESTURE;
            }
        }
    }

    /// `award` over `EntityPool`: replace the award e-flags, arm the
    /// 2000 ms reward window.
    pub fn award_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
        flag: i32,
    ) -> Result<(), String> {
        team_client_of(pool, slot)?;
        let client = &mut pool.clients[slot];
        client.ps.e_flags = (client.ps.e_flags & !crate::q3_team_scoring::AWARDS_MASK) | flag;
        client.reward_time = crate::q3_team_scoring::award_time(host.time());
        Ok(())
    }

    /// `checkHurtCarrier` over `EntityPool`.
    pub fn check_hurt_carrier_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        target: usize,
        attacker: usize,
    ) {
        if !team_is_client(pool, target) || !team_is_client(pool, attacker) {
            return;
        }
        let target_client = &pool.clients[target];
        let flag = if target_client.sess.session_team == TEAM_RED {
            crate::q3_team_scoring::PW_BLUEFLAG
        } else {
            crate::q3_team_scoring::PW_REDFLAG
        };
        let carries =
            target_client.ps.powerups.get(flag as usize) != 0 || target_client.ps.generic1 != 0;
        let opposing = target_client.sess.session_team != pool.clients[attacker].sess.session_team;
        if carries && opposing {
            pool.clients[attacker].pers.team_state.last_hurt_carrier = (host.time() as f32) as i32;
        }
    }

    /// `fragBonuses` over `EntityPool`: carrier frag, danger-protect,
    /// base defense, and carrier defense scoring (TS order).
    pub fn frag_bonuses_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        target: usize,
        attacker: Option<usize>,
    ) {
        let Some(attacker) = attacker else { return };
        if !team_is_client(pool, target) || !team_is_client(pool, attacker) || target == attacker {
            return;
        }
        let game_type = host.game_type();
        let same = game_type >= GT_TEAM
            && pool.clients[target].sess.session_team == pool.clients[attacker].sess.session_team;
        if same {
            return;
        }
        let mission = host.missionpack();
        let time = host.time();
        let victim_team = pool.clients[target].sess.session_team;
        let opposing = other_team(victim_team);
        let flag = if victim_team == TEAM_RED {
            crate::q3_team_scoring::PW_REDFLAG
        } else {
            crate::q3_team_scoring::PW_BLUEFLAG
        };
        let enemy_flag = if game_type == crate::q3_team_scoring::GT_1FCTF {
            crate::q3_team_scoring::PW_NEUTRALFLAG
        } else if victim_team == TEAM_RED {
            crate::q3_team_scoring::PW_BLUEFLAG
        } else {
            crate::q3_team_scoring::PW_REDFLAG
        };
        let tokens = if mission && game_type == crate::q3_team_scoring::GT_HARVESTER {
            pool.clients[target].ps.generic1
        } else {
            0
        };
        let target_origin = team_origin(&pool.entities[target]);
        let defend = crate::q3_definitions::PERS_DEFEND_COUNT as usize;
        if pool.clients[target].ps.powerups.get(enemy_flag as usize) != 0 || tokens != 0 {
            let has_flag = pool.clients[target].ps.powerups.get(enemy_flag as usize) != 0;
            pool.clients[attacker].pers.team_state.last_fragged_carrier = (time as f32) as i32;
            let score = crate::q3_team_scoring::carrier_frag_score(has_flag, tokens, mission);
            host.add_score(pool, attacker, target_origin, score);
            pool.clients[attacker].pers.team_state.frag_carrier = pool.clients[attacker]
                .pers
                .team_state
                .frag_carrier
                .wrapping_add(1);
            let message = format!(
                "{}^7 fragged {}'s {} carrier!\n",
                pool.clients[attacker].pers.netname,
                team_name(victim_team),
                if has_flag { "flag" } else { "skull" }
            );
            let _ = self.print_message_exec(host, None, &message);
            for index in 0..pool.max_clients() as usize {
                if pool.entities[index].inuse && pool.clients[index].sess.session_team == opposing {
                    pool.clients[index].pers.team_state.last_hurt_carrier = 0;
                }
            }
            return;
        }
        let hurt_stamp = pool.clients[target].pers.team_state.last_hurt_carrier as f64;
        if pool.clients[target].pers.team_state.last_hurt_carrier != 0
            && crate::q3_team_scoring::hurt_open(hurt_stamp, (time as f32) as f64)
        {
            host.add_score(
                pool,
                attacker,
                target_origin,
                crate::q3_team_scoring::danger_score(mission),
            );
            pool.clients[attacker].pers.team_state.carrier_defense = pool.clients[attacker]
                .pers
                .team_state
                .carrier_defense
                .wrapping_add(1);
            pool.clients[target].pers.team_state.last_hurt_carrier = 0;
            let value = pool.clients[attacker].ps.persistant.get(defend) + 1;
            pool.clients[attacker].ps.persistant.set(defend, value);
            let _ = self.award_exec(pool, host, attacker, crate::q3_team_scoring::AWARD_DEFEND);
            return;
        }
        let killer_team = pool.clients[attacker].sess.session_team;
        let mut carrier: Option<usize> = None;
        let classname: &str;
        if mission && game_type == crate::q3_team_scoring::GT_OBELISK {
            if killer_team != TEAM_RED && killer_team != TEAM_BLUE {
                return;
            }
            classname = if killer_team == TEAM_RED {
                "team_redobelisk"
            } else {
                "team_blueobelisk"
            };
        } else if mission && game_type == crate::q3_team_scoring::GT_HARVESTER {
            classname = "team_neutralobelisk";
        } else {
            if killer_team != TEAM_RED && killer_team != TEAM_BLUE {
                return;
            }
            classname = if killer_team == TEAM_RED {
                "team_CTF_redflag"
            } else {
                "team_CTF_blueflag"
            };
            for index in 0..pool.max_clients() as usize {
                if pool.entities[index].inuse
                    && pool.clients[index].ps.powerups.get(flag as usize) != 0
                {
                    carrier = Some(index);
                    break;
                }
            }
        }
        let mut base: Option<usize> = None;
        let mut cursor: Option<usize> = None;
        while let Some(found) = team_find_classname(pool, cursor, classname) {
            cursor = Some(found);
            if pool.entities[found].flags & crate::game_state::GameFlags::DROPPED_ITEM == 0 {
                base = Some(found);
                break;
            }
        }
        let Some(base) = base else { return };
        let base_origin = team_origin(&pool.entities[base]);
        let attacker_origin = team_origin(&pool.entities[attacker]);
        let target_distance = team_distance(target_origin, base_origin);
        let attacker_distance = team_distance(attacker_origin, base_origin);
        let radius = crate::q3_team_scoring::DEFENSE_RADIUS;
        if ((target_distance < radius && host.in_pvs(base_origin, target_origin))
            || (attacker_distance < radius && host.in_pvs(base_origin, attacker_origin)))
            && killer_team != victim_team
        {
            host.add_score(
                pool,
                attacker,
                target_origin,
                crate::q3_team_scoring::base_defense_score(mission),
            );
            pool.clients[attacker].pers.team_state.base_defense = pool.clients[attacker]
                .pers
                .team_state
                .base_defense
                .wrapping_add(1);
            let value = pool.clients[attacker].ps.persistant.get(defend) + 1;
            pool.clients[attacker].ps.persistant.set(defend, value);
            let _ = self.award_exec(pool, host, attacker, crate::q3_team_scoring::AWARD_DEFEND);
            return;
        }
        if let Some(carrier) = carrier {
            if carrier != attacker {
                let carrier_origin = team_origin(&pool.entities[carrier]);
                let distance = team_distance(attacker_origin, carrier_origin);
                if ((distance < radius && host.in_pvs(carrier_origin, target_origin))
                    || (attacker_distance < radius && host.in_pvs(carrier_origin, attacker_origin)))
                    && killer_team != victim_team
                {
                    host.add_score(
                        pool,
                        attacker,
                        target_origin,
                        crate::q3_team_scoring::carrier_defense_score(mission),
                    );
                    pool.clients[attacker].pers.team_state.carrier_defense = pool.clients[attacker]
                        .pers
                        .team_state
                        .carrier_defense
                        .wrapping_add(1);
                    let value = pool.clients[attacker].ps.persistant.get(defend) + 1;
                    pool.clients[attacker].ps.persistant.set(defend, value);
                    let _ =
                        self.award_exec(pool, host, attacker, crate::q3_team_scoring::AWARD_DEFEND);
                }
            }
        }
    }

    /// `resetFlag` over `EntityPool`: free dropped copies, respawn the
    /// base flag, publish AT_BASE. Returns the base flag slot.
    pub fn reset_flag_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        team: i32,
    ) -> Option<usize> {
        let classname = match team {
            TEAM_RED => "team_CTF_redflag",
            TEAM_BLUE => "team_CTF_blueflag",
            0 => "team_CTF_neutralflag",
            _ => return None,
        };
        let mut base: Option<usize> = None;
        let mut cursor: Option<usize> = None;
        while let Some(found) = team_find_classname(pool, cursor, classname) {
            cursor = Some(found);
            if pool.entities[found].flags & crate::game_state::GameFlags::DROPPED_ITEM != 0 {
                pool.free(found, host.time() as i64);
            } else {
                base = Some(found);
                host.respawn_item(pool, found);
            }
        }
        self.set_flag_status_exec(host, team, AT_BASE);
        base
    }

    /// `resetFlags` over `EntityPool`.
    pub fn reset_flags_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
    ) {
        if host.game_type() == crate::q3_team_scoring::GT_CTF {
            self.reset_flag_exec(pool, host, TEAM_RED);
            self.reset_flag_exec(pool, host, TEAM_BLUE);
        } else if host.missionpack() && host.game_type() == crate::q3_team_scoring::GT_1FCTF {
            self.reset_flag_exec(pool, host, 0);
        }
    }

    fn flag_sound_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
        sound: i32,
    ) -> usize {
        let origin = team_origin(&pool.entities[slot]);
        let event = pool.temp_entity(
            host.map_start_time(),
            host.time() as i64,
            team_v3(origin),
            crate::q3_team_scoring::EV_GLOBAL_TEAM_SOUND,
        );
        pool.entities[event].event_parm = sound;
        event
    }

    /// `returnFlagSound` over `EntityPool` (null entity warns, as in TS).
    pub fn return_flag_sound_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: Option<usize>,
        team: i32,
    ) {
        let Some(slot) = slot else {
            host.warn("Warning:  NULL passed to Team_ReturnFlagSound\n".to_string());
            return;
        };
        self.flag_sound_exec(
            pool,
            host,
            slot,
            if team == TEAM_BLUE {
                RED_RETURN
            } else {
                BLUE_RETURN
            },
        );
    }

    /// `takeFlagSound` over `EntityPool` (10000 ms debounce stamps the
    /// victim flag's taken time).
    pub fn take_flag_sound_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: Option<usize>,
        team: i32,
    ) {
        let Some(slot) = slot else {
            host.warn("Warning:  NULL passed to Team_TakeFlagSound\n".to_string());
            return;
        };
        let time = host.time();
        if team == TEAM_RED {
            if self.state.blue_status != AT_BASE
                && self.state.blue_taken_time > time.wrapping_sub(10000)
            {
                return;
            }
            self.state.blue_taken_time = time;
        } else if team == TEAM_BLUE {
            if self.state.red_status != AT_BASE
                && self.state.red_taken_time > time.wrapping_sub(10000)
            {
                return;
            }
            self.state.red_taken_time = time;
        }
        self.flag_sound_exec(
            pool,
            host,
            slot,
            if team == TEAM_BLUE {
                RED_TAKEN
            } else {
                BLUE_TAKEN
            },
        );
    }

    /// `captureFlagSound` over `EntityPool`.
    pub fn capture_flag_sound_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: Option<usize>,
        team: i32,
    ) {
        let Some(slot) = slot else {
            host.warn("Warning:  NULL passed to Team_CaptureFlagSound\n".to_string());
            return;
        };
        self.flag_sound_exec(
            pool,
            host,
            slot,
            if team == TEAM_BLUE {
                BLUE_CAPTURE
            } else {
                RED_CAPTURE
            },
        );
    }

    /// `returnFlag` over `EntityPool`.
    pub fn return_flag_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        team: i32,
    ) {
        let base = self.reset_flag_exec(pool, host, team);
        self.return_flag_sound_exec(pool, host, base, team);
        let message = if team == 0 {
            "The flag has returned!\n".to_string()
        } else {
            format!("The {} flag has returned!\n", team_name(team))
        };
        let _ = self.print_message_exec(host, None, &message);
    }

    /// `freeEntity` over `EntityPool`: freeing a flag returns it.
    pub fn free_entity_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
    ) -> Result<(), String> {
        if let Some(team) = team_flag_team(pool, slot)? {
            self.return_flag_exec(pool, host, team);
        }
        Ok(())
    }

    /// `droppedFlagThink` over `EntityPool` (non-flag items act as free).
    pub fn dropped_flag_think_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
    ) -> Result<(), String> {
        let team = team_flag_team(pool, slot)?.unwrap_or(0);
        let base = self.reset_flag_exec(pool, host, team);
        self.return_flag_sound_exec(pool, host, base, team);
        Ok(())
    }

    /// `touchOurFlag` over `EntityPool` (dropped-flag return or capture).
    pub fn touch_our_flag_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        entity: usize,
        other: usize,
        team: i32,
    ) -> Result<i32, String> {
        team_client_of(pool, other)?;
        let mission = host.missionpack();
        let game_type = host.game_type();
        let time = host.time();
        let one_flag = mission && game_type == crate::q3_team_scoring::GT_1FCTF;
        let client_team = pool.clients[other].sess.session_team;
        let enemy_flag = if one_flag {
            crate::q3_team_scoring::PW_NEUTRALFLAG
        } else if client_team == TEAM_RED {
            crate::q3_team_scoring::PW_BLUEFLAG
        } else {
            crate::q3_team_scoring::PW_REDFLAG
        };
        let entity_origin = team_origin(&pool.entities[entity]);
        if !one_flag
            && pool.entities[entity].flags & crate::game_state::GameFlags::DROPPED_ITEM != 0
        {
            let message = format!(
                "{}^7 returned the {} flag!\n",
                pool.clients[other].pers.netname,
                team_name(team)
            );
            let _ = self.print_message_exec(host, None, &message);
            host.add_score(pool, other, entity_origin, if mission { 10 } else { 1 });
            pool.clients[other].pers.team_state.flag_recovery = pool.clients[other]
                .pers
                .team_state
                .flag_recovery
                .wrapping_add(1);
            pool.clients[other].pers.team_state.last_returned_flag = (time as f32) as i32;
            let base = self.reset_flag_exec(pool, host, team);
            self.return_flag_sound_exec(pool, host, base, team);
            return Ok(0);
        }
        if pool.clients[other].ps.powerups.get(enemy_flag as usize) == 0 {
            return Ok(0);
        }
        let message = if one_flag {
            format!(
                "{}^7 captured the flag!\n",
                pool.clients[other].pers.netname
            )
        } else {
            format!(
                "{}^7 captured the {} flag!\n",
                pool.clients[other].pers.netname,
                other_team_name(team)
            )
        };
        let _ = self.print_message_exec(host, None, &message);
        pool.clients[other].ps.powerups.set(enemy_flag as usize, 0);
        self.state.last_flag_capture = (time as f32) as i32;
        self.state.last_capture_team = team;
        self.add_team_score_exec(pool, host, entity_origin, client_team, 1);
        self.force_gesture_exec(pool, client_team);
        pool.clients[other].pers.team_state.captures =
            pool.clients[other].pers.team_state.captures.wrapping_add(1);
        host.rankings_capture(other);
        let _ = self.award_exec(pool, host, other, crate::q3_team_scoring::AWARD_CAPTURE);
        let captures = crate::q3_definitions::PERS_CAPTURES as usize;
        let value = pool.clients[other].ps.persistant.get(captures) + 1;
        pool.clients[other].ps.persistant.set(captures, value);
        host.add_score(
            pool,
            other,
            entity_origin,
            crate::q3_team_scoring::capture_score(mission),
        );
        self.capture_flag_sound_exec(pool, host, Some(entity), team);
        let assist = crate::q3_definitions::PERS_ASSIST_COUNT as usize;
        for index in 0..pool.max_clients() as usize {
            if !pool.entities[index].inuse {
                continue;
            }
            if pool.clients[index].sess.session_team != client_team {
                pool.clients[index].pers.team_state.last_hurt_carrier = -5;
                continue;
            }
            if index != other {
                host.add_score(
                    pool,
                    index,
                    entity_origin,
                    crate::q3_team_scoring::teammate_share(mission),
                );
            }
            let returned = pool.clients[index].pers.team_state.last_returned_flag as f64;
            let fragged = pool.clients[index].pers.team_state.last_fragged_carrier as f64;
            let now = (time as f32) as f64;
            let bonus = if crate::q3_team_scoring::assist_open(returned, now) {
                Some(crate::q3_team_scoring::return_assist_score(mission))
            } else if crate::q3_team_scoring::assist_open(fragged, now) {
                Some(crate::q3_team_scoring::frag_assist_score(mission))
            } else {
                None
            };
            if let Some(bonus) = bonus {
                host.add_score(pool, index, entity_origin, bonus);
                // TS credits the capturer's assists counter here (source bug kept).
                pool.clients[other].pers.team_state.assists =
                    pool.clients[other].pers.team_state.assists.wrapping_add(1);
                let value = pool.clients[index].ps.persistant.get(assist) + 1;
                pool.clients[index].ps.persistant.set(assist, value);
                let _ = self.award_exec(pool, host, index, crate::q3_team_scoring::AWARD_ASSIST);
            }
        }
        self.reset_flags_exec(pool, host);
        host.calculate_ranks(pool);
        Ok(0)
    }

    /// `touchEnemyFlag` over `EntityPool` (pickup; returns -1).
    pub fn touch_enemy_flag_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        entity: usize,
        other: usize,
        team: i32,
    ) -> Result<i32, String> {
        team_client_of(pool, other)?;
        let mission = host.missionpack();
        let game_type = host.game_type();
        let time = host.time();
        let entity_origin = team_origin(&pool.entities[entity]);
        if mission && game_type == crate::q3_team_scoring::GT_1FCTF {
            let message = format!("{}^7 got the flag!\n", pool.clients[other].pers.netname);
            let _ = self.print_message_exec(host, None, &message);
            pool.clients[other].ps.powerups.set(
                crate::q3_team_scoring::PW_NEUTRALFLAG as usize,
                crate::q3_team_scoring::FLAG_POWERUP_TIME,
            );
            self.set_flag_status_exec(
                host,
                0,
                if team == TEAM_RED {
                    TAKEN_RED
                } else {
                    TAKEN_BLUE
                },
            );
        } else {
            let message = format!(
                "{}^7 got the {} flag!\n",
                pool.clients[other].pers.netname,
                team_name(team)
            );
            let _ = self.print_message_exec(host, None, &message);
            let powerup = crate::q3_team_scoring::flag_powerup(team);
            pool.clients[other]
                .ps
                .powerups
                .set(powerup as usize, crate::q3_team_scoring::FLAG_POWERUP_TIME);
            host.rankings_pickup_powerup(other, powerup);
            self.set_flag_status_exec(host, team, TAKEN);
        }
        host.add_score(pool, other, entity_origin, if mission { 10 } else { 0 });
        pool.clients[other].pers.team_state.flag_since = (time as f32) as i32;
        self.take_flag_sound_exec(pool, host, Some(entity), team);
        Ok(-1)
    }

    /// `pickupTeam` over `EntityPool`: obelisk/harvester item handling,
    /// then our/enemy flag dispatch by classname.
    pub fn pickup_team_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        entity: usize,
        other: usize,
    ) -> Result<i32, String> {
        team_client_of(pool, other)?;
        let game_type = host.game_type();
        if host.missionpack() {
            if game_type == crate::q3_team_scoring::GT_OBELISK {
                pool.free(entity, host.time() as i64);
                return Ok(0);
            }
            if game_type == crate::q3_team_scoring::GT_HARVESTER {
                if pool.entities[entity].spawnflags != pool.clients[other].sess.session_team {
                    pool.clients[other].ps.generic1 =
                        pool.clients[other].ps.generic1.wrapping_add(1);
                }
                pool.free(entity, host.time() as i64);
                return Ok(0);
            }
        }
        let team = match pool.entities[entity].classname.as_deref() {
            Some("team_CTF_redflag") => Some(TEAM_RED),
            Some("team_CTF_blueflag") => Some(TEAM_BLUE),
            Some("team_CTF_neutralflag") if host.missionpack() => Some(0),
            _ => None,
        };
        let Some(team) = team else {
            let _ = self.print_message_exec(
                host,
                Some(other),
                "Don't know what team the flag is on.\n",
            );
            return Ok(0);
        };
        let client_team = pool.clients[other].sess.session_team;
        if host.missionpack() && game_type == crate::q3_team_scoring::GT_1FCTF {
            if team == 0 {
                return self.touch_enemy_flag_exec(pool, host, entity, other, client_team);
            }
            return if team != client_team {
                self.touch_our_flag_exec(pool, host, entity, other, client_team)
            } else {
                Ok(0)
            };
        }
        if team == client_team {
            self.touch_our_flag_exec(pool, host, entity, other, team)
        } else {
            self.touch_enemy_flag_exec(pool, host, entity, other, team)
        }
    }

    /// `getLocation` over `EntityPool`: nearest PVS-visible location on
    /// the `next_train` chain from the host location head.
    pub fn get_location_exec(
        &mut self,
        pool: &crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
    ) -> Option<usize> {
        let origin = team_origin(&pool.entities[slot]);
        let mut best: Option<usize> = None;
        let mut best_length = 3.0 * 8192.0 * 8192.0;
        let mut cursor = host.location_head();
        while let Some(location) = cursor {
            let location_origin = team_origin(&pool.entities[location]);
            let dx = origin[0] - location_origin[0];
            let dy = origin[1] - location_origin[1];
            let dz = origin[2] - location_origin[2];
            let length = dx * dx + dy * dy + dz * dz;
            if length <= best_length && host.in_pvs(origin, location_origin) {
                best_length = length;
                best = Some(location);
            }
            cursor = pool.entities[location].next_train;
        }
        best
    }

    /// `getLocationMessage` over `EntityPool` (count clamped to a color
    /// digit; `capacity` caps the formatted length like `gameFormat`).
    pub fn get_location_message_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
        capacity: usize,
    ) -> Option<String> {
        let location = self.get_location_exec(pool, host, slot)?;
        let entity = &mut pool.entities[location];
        let message = entity.message.clone().unwrap_or_default();
        let text = if entity.count != 0 {
            entity.count = entity.count.clamp(0, 7);
            format!("^{}{}^7", entity.count, message)
        } else {
            message
        };
        Some(text.chars().take(capacity).collect())
    }

    /// `teamplayInfoMessage` over `EntityPool`: `tinfo` server command
    /// with one entry per in-use teammate (cap 32 / 8192 chars). The
    /// entity-state powerup bitmask is derived from the client's
    /// powerup slots (no `s.powerups` storage on `GameEntity`).
    pub fn teamplay_info_message_exec(
        &mut self,
        pool: &crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
    ) -> Result<(), String> {
        team_client_of(pool, slot)?;
        if !pool.clients[slot].pers.team_info {
            return Ok(());
        }
        // TS first validates/sorts the sorted-client prefix; the output
        // loop below never reads it (source quirk kept as validation).
        let sorted = host.sorted_clients();
        let mut seen = 0usize;
        for index in 0..pool.max_clients() as usize {
            if seen >= 32 {
                break;
            }
            let number = sorted
                .get(index)
                .copied()
                .ok_or_else(|| format!("Missing sorted client slot {index}"))?;
            if number >= 0
                && (number as usize) < pool.entities.len()
                && pool.entities[number as usize].inuse
                && pool.clients[number as usize].sess.session_team
                    == pool.clients[slot].sess.session_team
            {
                seen += 1;
            }
        }
        let team = pool.clients[slot].sess.session_team;
        let mut message = String::new();
        let mut count = 0;
        for index in 0..pool.max_clients() as usize {
            if count >= 32 {
                break;
            }
            if !pool.entities[index].inuse || pool.clients[index].sess.session_team != team {
                continue;
            }
            let client = &pool.clients[index];
            let schema = crate::stat_schema(&client.ps.product);
            let mut powerups = 0i32;
            for bit in 0..client.ps.powerups.len() {
                if client.ps.powerups.get(bit) != 0 {
                    powerups |= 1 << bit;
                }
            }
            let entry = format!(
                " {} {} {} {} {} {}",
                index,
                client.pers.team_state.location,
                client.ps.health().max(0),
                client.ps.stats.get(schema.armor).max(0),
                client.ps.weapon,
                powerups
            );
            if message.len() + entry.len() > 8192 {
                break;
            }
            message += &entry;
            count += 1;
        }
        host.send_server_command(slot as i32, format!("tinfo {count} {message}"));
        Ok(())
    }

    /// `checkTeamStatus` over `EntityPool`: 1 s cadence location refresh
    /// + teamplay info fan-out for red/blue clients.
    pub fn check_team_status_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
    ) {
        let time = host.time();
        if time.wrapping_sub(self.last_team_location_time) <= 1000 {
            return;
        }
        self.last_team_location_time = time;
        for index in 0..pool.max_clients() as usize {
            if pool.clients[index].pers.connected != crate::game_state::ConnectionState::Connected {
                continue;
            }
            let team = pool.clients[index].sess.session_team;
            if pool.entities[index].inuse && (team == TEAM_RED || team == TEAM_BLUE) {
                let location = self.get_location_exec(pool, host, index);
                pool.clients[index].pers.team_state.location =
                    location.map(|slot| pool.entities[slot].health).unwrap_or(0);
            }
        }
        for index in 0..pool.max_clients() as usize {
            if pool.clients[index].pers.connected != crate::game_state::ConnectionState::Connected {
                continue;
            }
            let team = pool.clients[index].sess.session_team;
            if pool.entities[index].inuse && (team == TEAM_RED || team == TEAM_BLUE) {
                let _ = self.teamplay_info_message_exec(pool, host, index);
            }
        }
    }

    fn obelisk_model_slot(
        &self,
        pool: &crate::game_state::EntityPool,
        slot: usize,
    ) -> Result<usize, String> {
        pool.entities[slot]
            .activator
            .ok_or_else(|| "Obelisk callback requires its spawned model entity".to_string())
    }

    fn obelisk_team_of(
        &self,
        pool: &crate::game_state::EntityPool,
        slot: usize,
    ) -> Result<i32, String> {
        match pool.entities[slot].spawnflags {
            0 | TEAM_RED | TEAM_BLUE | TEAM_SPECTATOR => Ok(pool.entities[slot].spawnflags),
            _ => Err("Spawned obelisk has no source team".to_string()),
        }
    }

    /// `obeliskRegen` think over `EntityPool`: reschedule, heal, restage
    /// the model. `Ok(None)` at full health (TS returns before staging).
    pub fn obelisk_regen_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
    ) -> Result<Option<ObeliskStage>, String> {
        let settings = host.obelisk_settings()?;
        pool.entities[slot].nextthink = self.obelisk_regen_time(host.time(), &settings);
        if pool.entities[slot].health >= settings.health {
            return Ok(None);
        }
        pool.add_event(
            slot,
            crate::q3_team_scoring::EV_POWERUP_REGEN,
            0,
            host.time() as i64,
        );
        let health = self.obelisk_regen_health(pool.entities[slot].health, &settings);
        pool.entities[slot].health = health;
        let model = self.obelisk_model_slot(pool, slot)?;
        Ok(Some(ObeliskStage {
            model_slot: model,
            modelindex: -1,
            modelindex2: self.obelisk_model_index(health, &settings),
            frame: 0,
            event: 0,
        }))
    }

    /// `obeliskRespawn` think over `EntityPool` (think rebinding to the
    /// regen callback is host-bound; the schedule lands here).
    pub fn obelisk_respawn_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &impl TeamHost,
        slot: usize,
    ) -> Result<ObeliskStage, String> {
        let settings = host.obelisk_settings()?;
        pool.entities[slot].takedamage = true;
        pool.entities[slot].health = settings.health;
        pool.entities[slot].nextthink = self.obelisk_regen_time(host.time(), &settings);
        let model = self.obelisk_model_slot(pool, slot)?;
        Ok(ObeliskStage {
            model_slot: model,
            modelindex: -1,
            modelindex2: -1,
            frame: 0,
            event: 0,
        })
    }

    /// `obeliskDie` over `EntityPool`: opposing team scores, attacker is
    /// rewarded, respawn is scheduled, attacked stamps reset.
    pub fn obelisk_die_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
        attacker: Option<usize>,
    ) -> Result<ObeliskStage, String> {
        let team = self.obelisk_team_of(pool, slot)?;
        let opposing = other_team(team);
        let origin = team_origin(&pool.entities[slot]);
        self.add_team_score_exec(pool, host, origin, opposing, 1);
        self.force_gesture_exec(pool, opposing);
        host.calculate_ranks(pool);
        let settings = host.obelisk_settings()?;
        pool.entities[slot].takedamage = false;
        pool.entities[slot].nextthink = self.obelisk_respawn_time(host.time(), &settings);
        let model = self.obelisk_model_slot(pool, slot)?;
        pool.add_event(
            model,
            crate::q3_team_scoring::EV_OBELISKEXPLODE,
            0,
            host.time() as i64,
        );
        if let Some(attacker) = attacker {
            if team_is_client(pool, attacker) {
                host.add_score(pool, attacker, origin, 100);
                let _ =
                    self.award_exec(pool, host, attacker, crate::q3_team_scoring::AWARD_CAPTURE);
                let captures = crate::q3_definitions::PERS_CAPTURES as usize;
                let value = pool.clients[attacker].ps.persistant.get(captures) + 1;
                pool.clients[attacker].ps.persistant.set(captures, value);
            }
        }
        self.state.red_obelisk_attacked_time = 0;
        self.state.blue_obelisk_attacked_time = 0;
        Ok(ObeliskStage {
            model_slot: model,
            modelindex: -1,
            modelindex2: 255,
            frame: 2,
            event: crate::q3_team_scoring::EV_OBELISKEXPLODE,
        })
    }

    /// `obeliskTouch` over `EntityPool` (harvester skull deposit).
    pub fn obelisk_touch_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
        other: usize,
    ) -> Result<(), String> {
        if !team_is_client(pool, other)
            || other_team(pool.clients[other].sess.session_team) != pool.entities[slot].spawnflags
        {
            return Ok(());
        }
        let tokens = pool.clients[other].ps.generic1;
        if tokens <= 0 {
            return Ok(());
        }
        let message = format!(
            "{}^7 brought in {} skull{}.\n",
            pool.clients[other].pers.netname,
            tokens,
            if tokens != 0 { "s" } else { "" }
        );
        let _ = self.print_message_exec(host, None, &message);
        let origin = team_origin(&pool.entities[slot]);
        let team = pool.clients[other].sess.session_team;
        self.add_team_score_exec(pool, host, origin, team, tokens);
        self.force_gesture_exec(pool, team);
        host.add_score(pool, other, origin, 100i32.wrapping_mul(tokens));
        let _ = self.award_exec(pool, host, other, crate::q3_team_scoring::AWARD_CAPTURE);
        let captures = crate::q3_definitions::PERS_CAPTURES as usize;
        let value = pool.clients[other].ps.persistant.get(captures) + tokens;
        pool.clients[other].ps.persistant.set(captures, value);
        pool.clients[other].ps.generic1 = 0;
        host.calculate_ranks(pool);
        let team = self.obelisk_team_of(pool, slot)?;
        self.capture_flag_sound_exec(pool, host, Some(slot), team);
        Ok(())
    }

    /// `obeliskPain` over `EntityPool`: tenth-damage score credit; the
    /// pain event fires only from model frame 0 (host-staged frame in).
    pub fn obelisk_pain_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
        attacker: Option<usize>,
        amount: i32,
        model_frame: i32,
    ) -> Result<ObeliskStage, String> {
        let actual_damage = self.obelisk_pain_damage(amount);
        let settings = host.obelisk_settings()?;
        let model = self.obelisk_model_slot(pool, slot)?;
        let modelindex2 = self.obelisk_model_index(pool.entities[slot].health, &settings);
        if model_frame == 0 {
            pool.add_event(
                slot,
                crate::q3_team_scoring::EV_OBELISKPAIN,
                0,
                host.time() as i64,
            );
        }
        if let Some(attacker) = attacker {
            let origin = team_origin(&pool.entities[slot]);
            host.add_score(pool, attacker, origin, actual_damage);
        }
        Ok(ObeliskStage {
            model_slot: model,
            modelindex: -1,
            modelindex2,
            frame: 1,
            event: if model_frame == 0 {
                crate::q3_team_scoring::EV_OBELISKPAIN
            } else {
                0
            },
        })
    }

    /// `spawnObelisk` over `EntityPool`: spawn, arm (obelisk gametype),
    /// ground-snap unless `spawnflags & 1`, stamp the team, link.
    /// Callback (`die`/`pain`/`think`/`touch`) and bounds/contents
    /// binding stay host-bound (no `GameEntity` storage).
    pub fn spawn_obelisk_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        origin: [f64; 3],
        team: i32,
        spawnflags: i32,
    ) -> Result<usize, String> {
        let settings = host.obelisk_settings()?;
        let game_type = host.game_type();
        let slot = pool.spawn(host.map_start_time(), host.time() as i64);
        pool.entities[slot].origin = team_v3(origin);
        pool.entities[slot].flags = crate::game_state::GameFlags::NO_KNOCKBACK;
        if game_type == crate::q3_team_scoring::GT_OBELISK {
            pool.entities[slot].takedamage = true;
            pool.entities[slot].health = settings.health;
            pool.entities[slot].nextthink = self.obelisk_regen_time(host.time(), &settings);
        }
        if spawnflags & 1 == 0 {
            let raised = [origin[0], origin[1], origin[2] + 1.0];
            match host.obelisk_ground(raised) {
                Some(point) => pool.entities[slot].origin = team_v3(point),
                None => {
                    let classname = pool.entities[slot].classname.clone().unwrap_or_default();
                    host.warn(format!(
                        "SpawnObelisk: {} startsolid at ({} {} {})\n",
                        classname, origin[0] as i32, origin[1] as i32, origin[2] as i32
                    ));
                    pool.entities[slot].origin = team_v3(origin);
                }
            }
        }
        pool.entities[slot].spawnflags = team;
        let _ = pool.link(slot);
        Ok(slot)
    }

    /// `spawnTeamObelisk` over `EntityPool` (frees the model at or below
    /// GT_TEAM; stages `modelindex = team` for the host).
    pub fn spawn_team_obelisk_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
        team: i32,
    ) -> Result<Option<ObeliskStage>, String> {
        host.obelisk_settings()?;
        let game_type = host.game_type();
        if game_type <= GT_TEAM {
            pool.free(slot, host.time() as i64);
            return Ok(None);
        }
        let mut stage = ObeliskStage {
            model_slot: slot,
            modelindex: team,
            modelindex2: -1,
            frame: -1,
            event: 0,
        };
        if game_type == crate::q3_team_scoring::GT_OBELISK
            || game_type == crate::q3_team_scoring::GT_HARVESTER
        {
            let origin = team_origin(&pool.entities[slot]);
            let spawnflags = pool.entities[slot].spawnflags;
            let obelisk = self.spawn_obelisk_exec(pool, host, origin, team, spawnflags)?;
            pool.entities[obelisk].activator = Some(slot);
            if game_type == crate::q3_team_scoring::GT_OBELISK {
                stage.modelindex2 = 255;
                stage.frame = 0;
            }
        }
        let _ = pool.link(slot);
        Ok(Some(stage))
    }

    /// `spawnNeutralObelisk` over `EntityPool` (harvester keeps the
    /// spawned neutral obelisk slot on the runtime).
    pub fn spawn_neutral_obelisk_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
    ) -> Result<Option<ObeliskStage>, String> {
        host.obelisk_settings()?;
        let game_type = host.game_type();
        if game_type != crate::q3_team_scoring::GT_1FCTF
            && game_type != crate::q3_team_scoring::GT_HARVESTER
        {
            pool.free(slot, host.time() as i64);
            return Ok(None);
        }
        if game_type == crate::q3_team_scoring::GT_HARVESTER {
            let origin = team_origin(&pool.entities[slot]);
            let spawnflags = pool.entities[slot].spawnflags;
            self.neutral_obelisk_slot =
                Some(self.spawn_obelisk_exec(pool, host, origin, 0, spawnflags)?);
        }
        let _ = pool.link(slot);
        Ok(Some(ObeliskStage {
            model_slot: slot,
            modelindex: 0,
            modelindex2: -1,
            frame: -1,
            event: 0,
        }))
    }

    /// `checkObeliskAttack` execution over `EntityPool`: same-team
    /// attackers report `true` (suicide, no sound); otherwise the 20 s
    /// announce window fires the attacked sound and restamps. The TS
    /// `die === obeliskDie` identity gate has no callback storage here
    /// and stays host-bound.
    pub fn check_obelisk_attack_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        obelisk: usize,
        attacker: usize,
    ) -> bool {
        if !team_is_client(pool, attacker) {
            return false;
        }
        let obelisk_team = pool.entities[obelisk].spawnflags;
        if obelisk_team == pool.clients[attacker].sess.session_team {
            return true;
        }
        let red = obelisk_team == TEAM_RED;
        let blue = obelisk_team == TEAM_BLUE;
        let time = host.time();
        let open =
            (red && crate::q3_team_scoring::obelisk_attack_window_open(
                self.state.red_obelisk_attacked_time,
                time,
            )) || (blue
                && crate::q3_team_scoring::obelisk_attack_window_open(
                    self.state.blue_obelisk_attacked_time,
                    time,
                ));
        if open {
            self.flag_sound_exec(
                pool,
                host,
                obelisk,
                if red {
                    RED_OBELISK_ATTACKED
                } else {
                    BLUE_OBELISK_ATTACKED
                },
            );
            if red {
                self.state.red_obelisk_attacked_time = time;
            } else {
                self.state.blue_obelisk_attacked_time = time;
            }
        }
        false
    }

    /// `bindSaveCallbacks`: the interned callback names (the Rust pool
    /// has no callback registry; hosts bind these to the exec methods).
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.team-arena.team.obeliskRespawn.think",
            "q3.team-arena.team.obeliskDie.think",
            "q3.team-arena.team.spawnObelisk.die",
            "q3.team-arena.team.spawnObelisk.pain",
            "q3.team-arena.team.spawnObelisk.touch",
        ]
    }

    /// Host-loop dispatch for the team spawn families: `TeamPoint`
    /// runs the empty `spawnTeamPoint` native and links the entity
    /// (matching the link steps of the obelisk execs in this module);
    /// the obelisk kinds run the `spawnTeamObelisk` /
    /// `spawnNeutralObelisk` execs. Other families report `Other` so
    /// the host loop can route them to their own handlers.
    pub fn dispatch_team_spawn_exec(
        &mut self,
        pool: &mut crate::game_state::EntityPool,
        host: &mut impl TeamHost,
        slot: usize,
        kind: crate::q3_map_spawns::SpawnHandlerKind,
    ) -> Result<TeamSpawnOutcome, String> {
        use crate::q3_map_spawns::SpawnHandlerKind;
        match kind {
            SpawnHandlerKind::TeamPoint => {
                spawn_team_point(&mut pool.entities[slot]);
                let _ = pool.link(slot);
                Ok(TeamSpawnOutcome::TeamPoint)
            }
            SpawnHandlerKind::ObeliskRed => self
                .spawn_team_obelisk_exec(pool, host, slot, TEAM_RED)
                .map(TeamSpawnOutcome::Obelisk),
            SpawnHandlerKind::ObeliskBlue => self
                .spawn_team_obelisk_exec(pool, host, slot, TEAM_BLUE)
                .map(TeamSpawnOutcome::Obelisk),
            SpawnHandlerKind::ObeliskNeutral => self
                .spawn_neutral_obelisk_exec(pool, host, slot)
                .map(TeamSpawnOutcome::Obelisk),
            _ => Ok(TeamSpawnOutcome::Other),
        }
    }
}
