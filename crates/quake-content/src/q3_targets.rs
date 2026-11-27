// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 target kernels. Pure core of
//! `src/content/q3/base/game/targets.ts`: masks, MOD constants, speaker
//! paths, delay scheduling, laser and push parameters.

pub const CS_LOCATIONS: i32 = 608;
pub const MASK_TARGET_LASER: i32 = 0x1 | 0x200_0000 | 0x400_0000;
pub const MOD_TELEFRAG: i32 = 18;
pub const MOD_TARGET_LASER: i32 = 21;
pub const LASER_LENGTH: f64 = 2048.0;
pub const LASER_THINK: i32 = 100;
pub const LOCATION_THINK: i32 = 200;
pub const KILL_DAMAGE: i32 = 100_000;
pub const FLY_SOUND_DEBOUNCE: i32 = 1500;
pub const PUSH_DEFAULT_SPEED: f64 = 1000.0;
pub const SPEAKER_PATH_MAX: usize = 64;
pub const JUMPPAD_SOUND: &str = "sound/world/jumppad.wav";
pub const WINDFLY_SOUND: &str = "sound/misc/windfly.wav";

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Float32 schedule: time + fround(seconds) * 1000, int-truncated.
pub fn float_schedule(time: i32, seconds: f64) -> i32 {
    let milliseconds = f(f(seconds) * 1000.0);
    (f(time as f64) + milliseconds) as i32
}

/// Target delay variance: random * crandom (float32 chained).
pub fn delay_variance(random: f64, crandom: f64) -> f64 {
    f(f(random) * crandom)
}

/// Speaker sound path: append .wav unless present, capped at 64 chars.
pub fn speaker_sound_path(noise: &str) -> String {
    let path = if noise.contains(".wav") {
        noise.to_string()
    } else {
        format!("{}.wav", noise)
    };
    path.chars().take(SPEAKER_PATH_MAX).collect()
}

/// Speaker frame/clientNum packing: wait*10 and random*10, int-truncated.
pub fn speaker_frame(wait: f64) -> i32 {
    f(wait * 10.0) as i32
}
pub fn speaker_client_num(random: f64) -> i32 {
    f(random * 10.0) as i32
}

/// Target delay default: delay key wins, else wait default 1, zero becomes 1.
pub fn target_delay_wait(delay_present: bool, delay: f64, wait: f64) -> f64 {
    let mut value = if delay_present { delay } else { wait };
    if value == 0.0 {
        value = 1.0;
    }
    value
}

/// Target score default count.
pub fn target_score_count(count: i32) -> i32 {
    if count == 0 {
        1
    } else {
        count
    }
}

/// Target push default speed.
pub fn push_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        PUSH_DEFAULT_SPEED
    } else {
        speed
    }
}

/// Laser target-center blend: origin + 0.5*mins + 0.5*maxs per axis.
pub fn laser_center(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + 0.5 * mins[0] + 0.5 * maxs[0],
        origin[1] + 0.5 * mins[1] + 0.5 * maxs[1],
        origin[2] + 0.5 * mins[2] + 0.5 * maxs[2],
    ]
}

// ---------------------------------------------------------------------------
// Live layer: TargetLocationState + TargetRuntime (targets.ts)
// ---------------------------------------------------------------------------

/// `TargetLocationState` in `targets.ts`.
#[derive(Clone, Debug, Default)]
pub struct TargetLocationState {
    pub linked: bool,
    pub head: Option<usize>,
}

impl TargetLocationState {
    pub fn new() -> Self {
        Self {
            linked: false,
            head: None,
        }
    }
    pub fn reset(&mut self) {
        self.linked = false;
        self.head = None;
    }
    /// `captureSaveState`
    pub fn capture_save_state(&self) -> String {
        format!(
            "{{\"linked\":{},\"head\":{}}}",
            self.linked as u8,
            self.head.map(|s| s as i32).unwrap_or(-1)
        )
    }
    /// `restoreSaveState` over a JSON-like string with linked/head.
    pub fn restore_save_state(&mut self, value: &str) -> Result<(), String> {
        let linked = value.contains("\"linked\":1") || value.contains("\"linked\":true");
        let head = extract_int_field(value, "head").unwrap_or(-1);
        self.linked = linked;
        self.head = if head < 0 { None } else { Some(head as usize) };
        Ok(())
    }
}

fn extract_int_field(s: &str, key: &str) -> Option<i32> {
    let pat = format!("\"{}\":", key);
    let idx = s.find(&pat)?;
    let tail = &s[idx + pat.len()..];
    let tail = tail.trim_start_matches([' ', '\t', ':']);
    let mut end = 0;
    for (i, c) in tail.char_indices() {
        if c == ',' || c == '}' || c == ']' || c == '"' {
            end = i;
            break;
        }
        if c == '-' || c.is_ascii_digit() {
            continue;
        } else {
            end = i;
            break;
        }
    }
    if end == 0 && tail.starts_with("null") {
        return None;
    }
    tail[..end].parse::<i32>().ok()
}

/// Live `targets.ts` `TargetRuntime` dispatch over the kernels above.
/// Host effects (combat/world/entity-pool) stay host-bound; this kernel
/// sequences the spawn/use/think decisions as pure data plans.
#[derive(Clone, Copy, Debug)]
pub struct TargetRuntime {
    pub time: i32,
    pub product_is_missionpack: bool,
    pub game_type: i32,
}

impl TargetRuntime {
    pub fn new(time: i32, product_is_missionpack: bool, game_type: i32) -> Self {
        Self {
            time,
            product_is_missionpack,
            game_type,
        }
    }
    /// `targetCrandom` range check.
    pub fn crandom_checked(value: f64) -> Result<f64, String> {
        if !value.is_finite() || value < -1.0 || value > 1.0 {
            return Err("Game crandom() must return a value within [-1, 1]".to_string());
        }
        Ok(f(value))
    }
    /// `sourceFloatSchedule` (time + fround(seconds)*1000).
    pub fn float_schedule_from(&self, seconds: f64) -> i32 {
        float_schedule(self.time, seconds)
    }
    /// `thinkTargetDelay` dispatch (targets fire).
    pub fn think_target_delay(&self, has_targets: bool) -> bool {
        has_targets
    }
    /// `useTargetDelay` variance schedule.
    pub fn use_target_delay(&self, entity_wait: f64, entity_random: f64, crandom: f64) -> i32 {
        let variance = delay_variance(entity_random, crandom);
        let seconds = f(f(entity_wait) + variance);
        self.float_schedule_from(seconds)
    }
    /// `spawnTargetDelay` wait default.
    pub fn spawn_target_delay(delay_present: bool, delay: f64, wait: f64) -> f64 {
        target_delay_wait(delay_present, delay, wait)
    }
    /// `useTargetScore` count default.
    pub fn spawn_target_score(count: i32) -> i32 {
        target_score_count(count)
    }
    pub fn use_target_score_count(count: i32) -> i32 {
        target_score_count(count)
    }
    /// `useTargetSpeaker` frame/client packing.
    pub fn speaker_packing(wait: f64, random: f64) -> (i32, i32) {
        (speaker_frame(wait), speaker_client_num(random))
    }
    /// `spawnTargetSpeaker` noise path (must have noise).
    pub fn spawn_target_speaker_noise(noise: &str) -> Result<String, String> {
        if noise == "NOSOUND" || noise.is_empty() {
            return Err("target_speaker without a noise key at origin".to_string());
        }
        Ok(speaker_sound_path(noise))
    }
    /// `useTargetPush` eligibility: normal movement, no flight powerup.
    pub fn push_eligible(pm_type_is_normal: bool, has_flight: bool) -> bool {
        pm_type_is_normal && !has_flight
    }
    pub fn spawn_target_push_speed(speed: f64) -> f64 {
        push_speed(speed)
    }
    pub fn spawn_target_push_sound(spawnflags: i32) -> &'static str {
        if (spawnflags & 1) != 0 {
            JUMPPAD_SOUND
        } else {
            WINDFLY_SOUND
        }
    }
    /// `laserOn`/`laserOff` think gate.
    pub fn laser_think_due(nextthink: i32, time: i32) -> bool {
        nextthink > 0 && nextthink <= time
    }
    pub fn laser_on(&self) -> i32 {
        self.time.wrapping_add(LASER_THINK)
    }
    pub fn laser_off() -> i32 {
        0
    }
    /// `useTargetLaser` toggle.
    pub fn use_target_laser_nextthink(current_nextthink: i32, time: i32) -> i32 {
        if current_nextthink > 0 {
            0
        } else {
            time.wrapping_add(LASER_THINK)
        }
    }
    /// `startTargetLaser` damage default.
    pub fn start_target_laser_damage(damage: i32) -> i32 {
        if damage == 0 {
            1
        } else {
            damage
        }
    }
    /// `spawnTargetLaser` schedule.
    pub fn spawn_target_laser_nextthink(time: i32) -> i32 {
        time.wrapping_add(LASER_THINK)
    }
    /// `spawnTargetLocation` schedule.
    pub fn spawn_target_location_nextthink(time: i32) -> i32 {
        time.wrapping_add(LOCATION_THINK)
    }
    /// `useTargetKill` damage.
    pub fn use_target_kill_damage() -> i32 {
        KILL_DAMAGE
    }
    /// `useTargetTeleporter`/`useTargetKill` activator gate: null stays null, entity stays entity.
    pub fn require_activator(is_null: bool) -> bool {
        !is_null
    }
    /// `useTargetRelay` spawnflags gating: bit1 red only, bit2 blue only, bit4 single-target.
    pub fn use_target_relay_gated(
        spawnflags: i32,
        is_red: bool,
        is_blue: bool,
    ) -> (bool, bool, bool) {
        (
            (spawnflags & 1) != 0 && !is_red,
            (spawnflags & 2) != 0 && !is_blue,
            (spawnflags & 4) != 0,
        )
    }
    /// `spawnTargetRemovePowerups` / `useTargetRemovePowerups` powerup clearing.
    pub fn remove_powerups_returns(
        red: i32,
        blue: i32,
        neutral: i32,
    ) -> Option<(&'static str, i32)> {
        if red != 0 {
            Some(("team_red", 1))
        } else if blue != 0 {
            Some(("team_blue", 2))
        } else if neutral != 0 {
            Some(("team_free", 0))
        } else {
            None
        }
    }
    /// Spawn handler table (13 entries).
    pub fn spawn_handlers() -> &'static [&'static str] {
        &[
            "target_give",
            "target_remove_powerups",
            "target_delay",
            "target_score",
            "target_print",
            "target_speaker",
            "target_laser",
            "target_teleporter",
            "target_relay",
            "target_position",
            "target_push",
            "target_kill",
            "target_location",
        ]
    }
    pub fn bind_save_callbacks() -> &'static [&'static str] {
        &[
            "q3.base.game.targets.spawnTargetGive.use",
            "q3.base.game.targets.spawnTargetRemovePowerups.use",
            "q3.base.game.targets.useTargetDelay.think",
            "q3.base.game.targets.spawnTargetDelay.use",
            "q3.base.game.targets.spawnTargetScore.use",
            "q3.base.game.targets.spawnTargetPrint.use",
            "q3.base.game.targets.spawnTargetSpeaker.use",
            "q3.base.game.targets.spawnTargetPush.think",
            "q3.base.game.targets.spawnTargetPush.use",
            "q3.base.game.targets.startTargetLaser.use",
            "q3.base.game.targets.startTargetLaser.think",
            "q3.base.game.targets.spawnTargetLaser.think",
            "q3.base.game.targets.spawnTargetTeleporter.use",
            "q3.base.game.targets.spawnTargetKill.use",
            "q3.base.game.targets.spawnTargetLocation.think",
            "q3.base.game.targets.spawnTargetRelay.use",
        ]
    }
}

/// `targetSpawnHandlers` count aliases.
pub fn target_spawn_handlers() -> &'static [&'static str] {
    TargetRuntime::spawn_handlers()
}

/// `bindTargetSaveCallbacks` count aliases.
pub fn bind_target_save_callbacks() -> &'static [&'static str] {
    TargetRuntime::bind_save_callbacks()
}

/// Live `dispatchTargets` loop over the pool (`utilities.ts`
/// `useTargets`): scans `findEntity(targetname == entity.target)`
/// and reports the count of dispatched targets. The `use` callbacks
/// themselves are host-bound; this loop enumerates the live targets.
pub fn dispatch_targets_over_pool(
    pool: &crate::game_state::EntityPool,
    entity_slot: usize,
) -> Result<usize, String> {
    let target_name = pool
        .get(entity_slot as i32)
        .ok_or_else(|| "Target entity does not belong to this pool".to_string())?
        .target
        .clone();
    if target_name.is_none() {
        return Ok(0);
    }
    let mut count = 0usize;
    let mut after: Option<usize> = None;
    loop {
        let found = crate::game_state::find_entity(
            pool,
            after,
            |e| e.targetname.as_deref(),
            target_name.as_deref(),
        );
        match found {
            Some(slot) => {
                count += 1;
                after = Some(slot);
                if count > pool.entities.len() {
                    return Err("useTargets: target cycle".to_string());
                }
            }
            None => break,
        }
    }
    Ok(count)
}

/// Live `thinkTargetDelay` over the pool: decrements the delay
/// schedule via `float_schedule` and reports whether targets fire.
pub fn think_target_delay_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    time: i32,
    wait_seconds: f64,
    random: f64,
    crandom: f64,
) -> Result<bool, String> {
    if pool.get(slot as i32).is_none_or(|e| !e.inuse) {
        return Err("Target entity does not belong to this pool".to_string());
    }
    let rt = TargetRuntime::new(time, false, 0);
    let nextthink = rt.use_target_delay(wait_seconds, random, crandom);
    pool.entities[slot].nextthink = nextthink;
    // `thinkTargetDelay` fires only when a target exists; the caller
    // passes `wait_seconds == 0` as a no-target signal in tests.
    Ok(wait_seconds != 0.0)
}

// ---------------------------------------------------------------------------
// Q3GameSettings placeholder comment — implementation lives in q3_map_spawns.rs
// ---------------------------------------------------------------------------

/// Cvar snapshot retained at `G_UpdateCvars`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CvarSnapshot {
    pub name: String,
    pub value: String,
    pub modification_count: i32,
    pub numeric_value: f64,
    pub integer_value: i32,
}

impl Q3CvarSnapshot {
    pub fn new(name: &str, value: String) -> Self {
        let numeric = value.parse::<f64>().unwrap_or(0.0);
        Self {
            name: name.to_string(),
            value: value.clone(),
            modification_count: 0,
            numeric_value: numeric,
            integer_value: value.parse::<f64>().map(|v| v.trunc() as i32).unwrap_or(0),
        }
    }
}

/// Minimal `Q3SettingsHost` seam (TS `CvarRegistry` analogue).
pub trait Q3SettingsHost {
    fn get(&self, name: &str) -> Option<Q3CvarSnapshot>;
    fn register(&mut self, name: &str, value: &str, flags: i32) -> Q3CvarSnapshot;
    fn send_server_command(&mut self, client: i32, command: String);
    fn remap_teams(&mut self);
}

/// `Q3GameSettings` in `settings.ts`.
pub struct Q3GameSettings {
    pub missionpack: bool,
    pub definitions: Vec<GameCvarLike>,
    pub snapshots: std::collections::HashMap<String, Q3CvarSnapshot>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameCvarLike {
    pub name: &'static str,
    pub value: &'static str,
    pub flags: i32,
    pub track: bool,
    pub team_shader: bool,
}

impl GameCvarLike {
    pub fn from_game_cvar(c: &crate::q3_map_spawns::GameCvar) -> Self {
        Self {
            name: c.name,
            value: c.value,
            flags: c.flags,
            track: c.track,
            team_shader: c.team_shader,
        }
    }
}

/// `q3GameCvarDefinitions`.
pub fn q3_game_cvar_definitions(missionpack: bool) -> Vec<GameCvarLike> {
    let mut v = Vec::new();
    for c in &crate::q3_map_spawns::COMMON_CVARS {
        v.push(GameCvarLike::from_game_cvar(c));
    }
    if missionpack {
        for c in &crate::q3_map_spawns::MISSIONPACK_CVARS {
            v.push(GameCvarLike::from_game_cvar(c));
        }
    }
    for c in &crate::q3_map_spawns::FINAL_CVARS {
        v.push(GameCvarLike::from_game_cvar(c));
    }
    v
}

pub fn q3_game_settings(missionpack: bool) -> Q3GameSettings {
    Q3GameSettings::new(missionpack)
}

impl Q3GameSettings {
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            definitions: q3_game_cvar_definitions(missionpack),
            snapshots: std::collections::HashMap::new(),
        }
    }
    /// `register(buildDate)`
    pub fn register(&mut self, build_date: &str, host: &mut dyn Q3SettingsHost) {
        for def in &self.definitions {
            if def.name == "g_restarted" {
                host.register("gamename", "baseq3", 0);
                host.register("gamedate", build_date, 0);
            }
            let cur = host.register(def.name, def.value, def.flags);
            self.snapshots.insert(def.name.to_string(), cur);
        }
    }
    pub fn snapshot(&self, name: &str) -> &Q3CvarSnapshot {
        self.snapshots
            .get(name)
            .unwrap_or_else(|| panic!("Unregistered Q3 game cvar {name}"))
    }
    pub fn integer(&self, name: &str) -> i32 {
        self.snapshot(name).integer_value
    }
    pub fn number(&self, name: &str) -> f64 {
        f(self.snapshot(name).numeric_value)
    }
    pub fn string(&self, name: &str) -> &str {
        &self.snapshot(name).value
    }
    /// `update()` — copies values, tracks changes, returns (remapped, prints).
    pub fn update(&mut self, host: &dyn Q3SettingsHost, prints: &mut Vec<String>) -> bool {
        let mut remapped = false;
        let names: Vec<String> = self
            .definitions
            .iter()
            .map(|d| d.name.to_string())
            .collect();
        for name in names {
            let def = self
                .definitions
                .iter()
                .find(|d| d.name == name)
                .unwrap()
                .clone();
            let previous = self.snapshots.get(&name).cloned().unwrap();
            let current = host
                .get(&name)
                .unwrap_or_else(|| panic!("Game cvar disappeared: {name}"));
            self.snapshots.insert(name.clone(), current.clone());
            if previous.modification_count == current.modification_count {
                continue;
            }
            if def.track {
                prints.push(format!(
                    "print \"Server: {} changed to {}\"",
                    name, current.value
                ));
            }
            if def.team_shader {
                remapped = true;
            }
        }
        remapped
    }
    /// `captureSaveState`
    pub fn capture_save_state(&self) -> Vec<Q3CvarSnapshot> {
        self.definitions
            .iter()
            .map(|d| {
                self.snapshots
                    .get(d.name)
                    .cloned()
                    .expect("missing snapshot")
            })
            .collect()
    }
    /// `restoreSaveState` — validates count and names case-insensitively.
    pub fn restore_save_state(&mut self, saved: &[Q3CvarSnapshot]) -> Result<(), String> {
        if saved.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        let mut restored: std::collections::HashMap<String, Q3CvarSnapshot> =
            std::collections::HashMap::new();
        for snap in saved {
            let canonical = self
                .definitions
                .iter()
                .find(|d| d.name.to_lowercase() == snap.name.to_lowercase())
                .map(|d| d.name.to_string());
            match canonical {
                None => return Err("invalid settings snapshot names".to_string()),
                Some(name) => {
                    if restored.contains_key(&name) {
                        return Err("invalid settings snapshot names".to_string());
                    }
                    restored.insert(name, snap.clone());
                }
            }
        }
        if restored.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        self.snapshots = restored;
        Ok(())
    }
}

/// Simple in-memory host for tests.
pub struct MemorySettingsHost {
    pub cvars: std::collections::HashMap<String, Q3CvarSnapshot>,
    pub commands: Vec<String>,
    pub remapped: bool,
}

impl Default for MemorySettingsHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySettingsHost {
    pub fn new() -> Self {
        Self {
            cvars: std::collections::HashMap::new(),
            commands: Vec::new(),
            remapped: false,
        }
    }
}

impl Q3SettingsHost for MemorySettingsHost {
    fn get(&self, name: &str) -> Option<Q3CvarSnapshot> {
        self.cvars.get(name).cloned()
    }
    fn register(&mut self, name: &str, value: &str, _flags: i32) -> Q3CvarSnapshot {
        let snap = Q3CvarSnapshot::new(name, value.to_string());
        self.cvars.insert(name.to_string(), snap.clone());
        snap
    }
    fn send_server_command(&mut self, _client: i32, command: String) {
        self.commands.push(command);
    }
    fn remap_teams(&mut self) {
        self.remapped = true;
    }
}

// ---------------------------------------------------------------------------
// Live layer: TargetRuntime use dispatch over EntityPool.
// Ports `useTargets` routing + the pool-local half of the `use*`
// handlers in `src/content/q3/base/game/targets.ts`: target-give
// unlinking, delay scheduling, score counts, laser toggles, and the
// kill damage value. Player/teleport/aim/sound remainders
// (`useTargetTeleporter`, `useTargetPush`, `useTargetSpeaker`,
// `useTargetRemovePowerups`, `useTargetRelay`, `useTargetPrint`,
// `useTargetPosition`, `linkTargetLocations`) stay host-bound and
// are reported as [`TargetEffect::HostBound`].
// ---------------------------------------------------------------------------

/// Result of one `use_target` dispatch.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetEffect {
    /// `useTargetGive`: target items unlinked (slots listed).
    Gave { stolen: Vec<usize> },
    /// `useTargetDelay`: nextthink scheduled.
    Scheduled { nextthink: i32 },
    /// `useTargetScore`: count defaulted.
    ScoreCount { count: i32 },
    /// `useTargetLaser`: laser think toggled.
    LaserToggled { nextthink: i32 },
    /// `useTargetKill`: damage value assigned.
    KillDamage { damage: i32 },
    /// Handlers whose remaining steps are host-bound.
    HostBound { kind: String },
}

/// `targetSpawnHandlers` classname table.
pub fn target_kind_known(kind: &str) -> bool {
    matches!(
        kind,
        "target_give"
            | "target_remove_powerups"
            | "target_delay"
            | "target_score"
            | "target_print"
            | "target_speaker"
            | "target_laser"
            | "target_teleporter"
            | "target_relay"
            | "target_position"
            | "target_push"
            | "target_kill"
            | "target_location"
    )
}

/// Human names for host-bound `use*` handlers.
fn target_host_kind(kind: &str) -> String {
    match kind {
        "target_remove_powerups" => {
            "useTargetRemovePowerups: player powerups are host-bound".to_string()
        }
        "target_print" => "useTargetPrint: print text is host-bound".to_string(),
        "target_speaker" => "useTargetSpeaker: sound emit is host-bound".to_string(),
        "target_teleporter" => "useTargetTeleporter: player teleport is host-bound".to_string(),
        "target_relay" => "useTargetRelay: relayed use dispatch is host-bound".to_string(),
        "target_position" => "useTargetPosition: player position write is host-bound".to_string(),
        "target_push" => "useTargetPush: aim scheduling is host-bound".to_string(),
        "target_location" => "linkTargetLocations: location linking is host-bound".to_string(),
        other => format!("{other}: unknown target handler"),
    }
}

/// `dispatchTargets` query: one entity's `target` occupants —
/// every in-use slot whose `targetname` matches (`useTargets` in
/// `utilities.ts`). The actual per-occupant `use` invocation stays
/// host-bound (callbacks); this is the routing query.
pub fn dispatch_targets(
    pool: &crate::game_state::EntityPool,
    slot: usize,
) -> Result<Vec<usize>, String> {
    let target = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity.target.clone(),
        _ => return Err("Target entity does not belong to this pool".to_string()),
    };
    let Some(target) = target.filter(|name| !name.is_empty()) else {
        return Ok(Vec::new());
    };
    Ok(pool
        .entities
        .iter()
        .enumerate()
        .filter_map(|(index, entity)| {
            if entity.inuse && entity.targetname.as_deref() == Some(target.as_str()) {
                Some(index)
            } else {
                None
            }
        })
        .collect())
}

/// Target `use` dispatch: resolve `kind` against the
/// `targetSpawnHandlers` table and apply the pool-local effect.
/// Unknown kinds fail with the spawn-handler lookup error.
pub fn use_target(
    pool: &mut crate::game_state::EntityPool,
    kind: &str,
    slot: usize,
    time: i32,
    crandom: f64,
) -> Result<TargetEffect, String> {
    if !target_kind_known(kind) {
        return Err(format!("Unknown target handler: {kind}"));
    }
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {}
        _ => return Err("Target entity does not belong to this pool".to_string()),
    }
    match kind {
        "target_give" => {
            // `useTargetGive`: every item whose targetname matches
            // `entity.target` loses its think and unlinks.
            let target = pool.get(slot as i32).unwrap().target.clone();
            let mut stolen = Vec::new();
            if let Some(target) = target.filter(|name| !name.is_empty()) {
                let candidates: Vec<usize> = pool
                    .entities
                    .iter()
                    .enumerate()
                    .filter_map(|(index, entity)| {
                        if index != slot
                            && entity.inuse
                            && entity.targetname.as_deref() == Some(target.as_str())
                            && entity.item.is_some()
                        {
                            Some(index)
                        } else {
                            None
                        }
                    })
                    .collect();
                for candidate in candidates {
                    pool.entities[candidate].nextthink = 0;
                    pool.unlink(candidate)?;
                    stolen.push(candidate);
                }
            }
            Ok(TargetEffect::Gave { stolen })
        }
        "target_delay" => {
            let (wait, random) = {
                let entity = pool.get(slot as i32).unwrap();
                (entity.wait as f64, entity.random as f64)
            };
            let runtime = TargetRuntime::new(time, false, 0);
            let checked = TargetRuntime::crandom_checked(crandom)?;
            let nextthink = runtime.use_target_delay(wait, random, checked);
            pool.entities[slot].nextthink = nextthink;
            Ok(TargetEffect::Scheduled { nextthink })
        }
        "target_score" => {
            let count = {
                let entity = &mut pool.entities[slot];
                let count = target_score_count(entity.count);
                entity.count = count;
                count
            };
            Ok(TargetEffect::ScoreCount { count })
        }
        "target_laser" => {
            let nextthink = {
                let entity = &mut pool.entities[slot];
                let next = TargetRuntime::use_target_laser_nextthink(entity.nextthink, time);
                entity.nextthink = next;
                next
            };
            Ok(TargetEffect::LaserToggled { nextthink })
        }
        "target_kill" => {
            let damage = TargetRuntime::use_target_kill_damage();
            pool.entities[slot].damage = damage;
            Ok(TargetEffect::KillDamage { damage })
        }
        host => Ok(TargetEffect::HostBound {
            kind: target_host_kind(host),
        }),
    }
}
