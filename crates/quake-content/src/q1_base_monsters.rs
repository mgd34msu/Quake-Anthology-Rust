// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base provider runtime. Port of `src/content/q1/base/provider.ts`
//! (`Q1Base` / `Q1CampaignState`) plus the monster helpers from
//! `src/content/q1/base/monsters.ts` that the provider owns.
//!
//! The provider has no independent frame loop; it owns lightning, finale,
//! kill-count rules and spawn/callback registration state.

use crate::q1_monsters::{monster_callback_full, HellKnightMelee, MonsterDriver};
use crate::q1_species::BASE_SPECIES;

/// Classic frame shift: knight_atk2-10 / old_thrash13-20 -> +1.
/// Matches the TS `^knight_atk(\d+)$` / `^old_thrash(\d+)$` full-match
/// regexes: only all-digit suffixes count.
pub fn classic_frame_shift(name: &str) -> i32 {
    let digits = if let Some(digits) = name.strip_prefix("knight_atk") {
        digits
    } else if let Some(digits) = name.strip_prefix("old_thrash") {
        digits
    } else {
        return 0;
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let Ok(index) = digits.parse::<i32>() else {
        return 0;
    };
    if name.starts_with("knight_atk") {
        if (2..=10).contains(&index) {
            1
        } else {
            0
        }
    } else if (13..=20).contains(&index) {
        1
    } else {
        0
    }
}
/// Frame step delay: 0.1s.
pub const FRAME_STEP_DELAY: f64 = 0.1;
/// Demon jump-touch hold: 0.5s.
pub const JUMP_HOLD: f64 = 0.5;
/// Boss shock frame by health after damage.
pub fn boss_shock_frame(health: i32) -> &'static str {
    if health >= 2 {
        "boss_shocka1"
    } else if health == 1 {
        "boss_shockb1"
    } else {
        "boss_shockc1"
    }
}
/// Victory frame.
pub const VICTORY_FRAME: i32 = 1;
/// Monster pain gate: probability chance vs. damage.
pub fn pain_gate(rand: f64, damage: f64) -> bool {
    rand * 200.0 > damage
}

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Campaign binding (`Q1CampaignState`): flags + skill.
#[derive(Clone, Debug, PartialEq)]
pub struct CampaignState {
    pub flags: i32,
    pub skill: i32,
}

impl CampaignState {
    pub fn new(flags: i32, skill: i32) -> Self {
        Self { flags, skill }
    }
    pub fn read_flags(&self) -> i32 {
        self.flags
    }
    pub fn write_flags(&mut self, flags: i32) {
        self.flags = flags;
    }
    pub fn set_skill(&mut self, skill: i32) {
        self.skill = skill;
    }
}

/// `Q1CampaignBinding` (`provider.ts`): campaign flags + skill seam.
/// `CampaignState` (`Q1CampaignState`) is the default binding. The TS
/// skill union (`0 | 1 | 2 | 3`) is not runtime-checked, matching
/// `set_skill` above.
pub trait Q1CampaignBinding {
    fn read_flags(&self) -> i32;
    fn write_flags(&mut self, flags: i32);
    fn set_skill(&mut self, skill: i32);
}

impl Q1CampaignBinding for CampaignState {
    fn read_flags(&self) -> i32 {
        CampaignState::read_flags(self)
    }
    fn write_flags(&mut self, flags: i32) {
        CampaignState::write_flags(self, flags);
    }
    fn set_skill(&mut self, skill: i32) {
        CampaignState::set_skill(self, skill);
    }
}

/// Provider-owned runtime state (`Q1Base` fields).
#[derive(Clone, Debug, PartialEq)]
pub struct BaseProviderState {
    pub campaign: CampaignState,
    pub lightning_end: f64,
    pub electrodes: Option<(u32, u32)>,
    pub finale_started: bool,
    pub finale_dismissed: bool,
    pub finale_finished_flag: bool,
    pub melee: HellKnightMelee,
    pub kill_count_rules: Vec<String>,
    pub spawns: Vec<String>,
    pub callbacks: Vec<String>,
}

impl Default for BaseProviderState {
    fn default() -> Self {
        Self {
            campaign: CampaignState::new(0, 1),
            lightning_end: -1.0,
            electrodes: None,
            finale_started: false,
            finale_dismissed: false,
            finale_finished_flag: false,
            melee: HellKnightMelee::default(),
            kill_count_rules: Vec::new(),
            spawns: Vec::new(),
            callbacks: Vec::new(),
        }
    }
}

/// Lightning outcome (provider `useLightning` / `fireLightning`).
#[derive(Clone, Debug, PartialEq)]
pub struct LightningOutcome {
    pub fired: bool,
    pub armed: bool,
    pub boss_shock: Option<String>,
    pub schedule_next: bool,
}

/// Finale step (provider `finale` / `finishFinale`).
#[derive(Clone, Debug, PartialEq)]
pub struct FinaleOutcome {
    pub stage: i32,
    pub next_timer: Option<String>,
    pub gib_count: usize,
    pub victory_frame: Option<i32>,
    pub teleport_origin: Option<[f64; 3]>,
    pub sound: Option<String>,
    pub lightstyle: Option<String>,
    pub next_frame: Option<String>,
}

/// Boss awake outcome (`monsters.ts` `awake`).
#[derive(Clone, Debug, PartialEq)]
pub struct BossAwakeOutcome {
    pub health: i32,
    pub model: String,
    pub solid: String,
    pub frame: String,
    pub damageable: bool,
}

impl BaseProviderState {
    pub fn new(skill: i32) -> Self {
        let mut state = Self::default();
        state.campaign.skill = skill;
        state
    }

    pub fn register_spawn(&mut self, classname: &str) -> Result<(), String> {
        if self.spawns.contains(&classname.to_string()) {
            return Err(format!("Duplicate Q1 spawn: {classname}"));
        }
        // Only base species plus map-entity classnames are valid here;
        // the full map list lives host-side, so accept any non-empty name
        // that the species table knows or looks like a map entity.
        if classname.is_empty() {
            return Err("Empty classname".to_string());
        }
        self.spawns.push(classname.to_string());
        Ok(())
    }

    pub fn register_callback(&mut self, name: &str) -> Result<(), String> {
        if self.callbacks.contains(&name.to_string()) {
            return Err(format!("Duplicate Q1 callback: {name}"));
        }
        self.callbacks.push(name.to_string());
        Ok(())
    }

    /// `Q1_BASE_CLASSNAMES`: base species classnames + map entities.
    pub fn base_classnames() -> Vec<String> {
        let mut out: Vec<String> = BASE_SPECIES
            .iter()
            .flat_map(|spec| spec.classnames.iter().map(|c| c.to_string()))
            .collect::<Vec<_>>();
        // Representative map-entity classnames from map-entities.ts.
        for name in [
            "func_door",
            "func_plat",
            "func_train",
            "ammo_rockets",
            "weapon_rocketlauncher",
            "point_start",
            "info_player_start",
        ] {
            out.push(name.to_string());
        }
        out
    }

    /// Register every base spawn + monster callback.
    pub fn register_all(&mut self) -> Result<Vec<String>, String> {
        for classname in Self::base_classnames() {
            self.register_spawn(&classname)?;
        }
        for name in monster_callback_full("base") {
            self.register_callback(&name)?;
        }
        self.register_callback("base:boss_awake")?;
        self.register_callback("base:lightning_use")?;
        self.register_callback("base:lightning_fire")?;
        self.register_callback("base:finale_2")?;
        self.register_callback("base:finale_3")?;
        self.register_callback("base:finale_wait")?;
        self.register_callback("base:finale_6")?;
        Ok(self.callbacks.clone())
    }

    pub fn next_hellknight_melee(&mut self) -> &'static str {
        self.melee.next()
    }

    pub fn register_kill_count_rule(&mut self, id: &str) -> Result<(), String> {
        if self.kill_count_rules.contains(&id.to_string()) {
            return Err(format!("Duplicate Q1 kill-count rule {id}"));
        }
        self.kill_count_rules.push(id.to_string());
        Ok(())
    }

    pub fn count_monster_kill(&self, rule_results: &[bool]) -> bool {
        rule_results.iter().all(|v| *v)
    }

    /// `Q1Base::useLightning`: pair-state gate + 1s window + boss shock.
    /// TS gate is `lightningEnd >= time + 1` (a second use within the
    /// one-second window is a no-op).
    pub fn use_lightning(
        &mut self,
        time: f64,
        electrodes_valid: bool,
        pair_states: (String, String),
        boss_health: Option<i32>,
    ) -> LightningOutcome {
        if self.lightning_end >= time + 1.0 {
            return LightningOutcome {
                fired: false,
                armed: false,
                boss_shock: None,
                schedule_next: false,
            };
        }
        if !electrodes_valid {
            return LightningOutcome {
                fired: false,
                armed: false,
                boss_shock: None,
                schedule_next: false,
            };
        }
        let (a, b) = pair_states;
        let valid = a == b && (a == "top" || a == "bottom");
        if !valid {
            return LightningOutcome {
                fired: false,
                armed: false,
                boss_shock: None,
                schedule_next: false,
            };
        }
        self.lightning_end = f(time + 1.0);
        let mut shock = None;
        if a == "top" {
            if let Some(health) = boss_health {
                if health > 0 {
                    let reduced = health - 1;
                    shock = Some(boss_shock_frame(reduced).to_string());
                }
            }
        }
        LightningOutcome {
            fired: true,
            armed: true,
            boss_shock: shock,
            schedule_next: true,
        }
    }

    /// Record the electrode pair armed by `useLightning` (TS
    /// `this.electrodes = [first, second]`).
    pub fn store_electrodes(&mut self, first: u32, second: u32) {
        self.electrodes = Some((first, second));
    }

    /// `Q1Base::fireLightning`: beam while time < end, else doors down.
    pub fn fire_lightning(&self, time: f64, electrodes_set: bool) -> bool {
        if !electrodes_set {
            return false;
        }
        time < self.lightning_end
    }

    /// `Q1Base::finale` (Shub death): stage 1 then timer.
    pub fn finale(&mut self) -> Result<FinaleOutcome, String> {
        if self.finale_started {
            return Ok(FinaleOutcome {
                stage: 0,
                next_timer: None,
                gib_count: 0,
                victory_frame: None,
                teleport_origin: None,
                sound: None,
                lightstyle: None,
                next_frame: None,
            });
        }
        self.finale_started = true;
        self.finale_dismissed = false;
        Ok(FinaleOutcome {
            stage: 1,
            next_timer: Some("base:finale_2".to_string()),
            gib_count: 0,
            victory_frame: None,
            teleport_origin: None,
            sound: None,
            lightstyle: None,
            next_frame: None,
        })
    }

    /// `Q1Base::finishFinale`: gib field + victory entity frame.
    pub fn finish_finale(&self, edition_classic: bool) -> FinaleOutcome {
        // z = 16; while (z <= 144) { ... z += 96 } -> 2 layers * 5 x * 5 y = 50 gibs.
        let gib_count = 2 * 5 * 5;
        let victory = if edition_classic {
            None
        } else {
            Some(VICTORY_FRAME)
        };
        FinaleOutcome {
            stage: 4,
            next_timer: if edition_classic {
                None
            } else {
                Some("base:finale_wait".to_string())
            },
            gib_count,
            victory_frame: victory,
            teleport_origin: None,
            sound: None,
            lightstyle: None,
            next_frame: None,
        }
    }

    /// Finale stage 2 (`base:finale_2`): teleport Shub, stage 2, timer.
    pub fn finale_step_2(&self, origin: [f64; 3]) -> FinaleOutcome {
        FinaleOutcome {
            stage: 2,
            next_timer: Some("base:finale_3".to_string()),
            gib_count: 0,
            victory_frame: None,
            teleport_origin: Some([origin[0], f(origin[1] - 100.0), origin[2]]),
            sound: Some("misc/r_tele1.wav".to_string()),
            lightstyle: None,
            next_frame: None,
        }
    }

    /// Finale stage 3 (`base:finale_3`): death sound, lightstyle, thrash.
    pub fn finale_step_3(&self) -> FinaleOutcome {
        FinaleOutcome {
            stage: 3,
            next_timer: None,
            gib_count: 0,
            victory_frame: None,
            teleport_origin: None,
            sound: Some("boss2/death.wav".to_string()),
            lightstyle: Some("abcdefghijklmlkjihgfedcb".to_string()),
            next_frame: Some("old_thrash1".to_string()),
        }
    }

    /// Finale wait (`base:finale_wait`): re-arm until finished, then stage 5.
    pub fn finale_wait(&self, has_finished: bool) -> FinaleOutcome {
        if !has_finished {
            return FinaleOutcome {
                stage: 0,
                next_timer: Some("base:finale_wait".to_string()),
                gib_count: 0,
                victory_frame: None,
                teleport_origin: None,
                sound: None,
                lightstyle: None,
                next_frame: None,
            };
        }
        FinaleOutcome {
            stage: 5,
            next_timer: Some("base:finale_6".to_string()),
            gib_count: 0,
            victory_frame: None,
            teleport_origin: None,
            sound: None,
            lightstyle: None,
            next_frame: None,
        }
    }

    /// Finale stage 6 (`base:finale_6`): stage 6; coop travel is host-side.
    pub fn finale_step_6(&self, coop: bool) -> FinaleOutcome {
        FinaleOutcome {
            stage: 6,
            next_timer: None,
            gib_count: 0,
            victory_frame: None,
            teleport_origin: None,
            sound: None,
            lightstyle: None,
            next_frame: if coop {
                Some("start".to_string())
            } else {
                None
            },
        }
    }

    /// `BaseMonster::awake` (boss): model/solid/health + rise frame.
    pub fn boss_awake(&self, skill: i32, _origin: [f64; 3]) -> BossAwakeOutcome {
        BossAwakeOutcome {
            health: if skill == 0 { 1 } else { 3 },
            model: "progs/boss.mdl".to_string(),
            solid: "slidebox".to_string(),
            frame: "boss_rise1".to_string(),
            damageable: false,
        }
    }

    pub fn mark_finale_finished(&mut self) {
        self.finale_finished_flag = true;
    }

    /// Wire `MonsterDriver` finale pendings into this provider.
    /// `oldone` death starts stage 1; `old_thrash20` finishes the finale.
    pub fn consume_finale_pending(
        &mut self,
        driver: &mut MonsterDriver,
        edition_classic: bool,
    ) -> Option<FinaleOutcome> {
        if driver.finale_pending {
            driver.finale_pending = false;
            if driver.species == "oldone" {
                return self.finale().ok();
            }
        }
        if driver.finish_finale_pending {
            driver.finish_finale_pending = false;
            self.mark_finale_finished();
            return Some(self.finish_finale(edition_classic));
        }
        None
    }

    pub fn dismiss_finale(&mut self) {
        self.finale_dismissed = true;
    }

    pub fn has_finished_finale(&self) -> bool {
        if !self.finale_dismissed && self.finale_finished_flag {
            true
        } else {
            self.finale_dismissed
        }
    }

    pub fn capture(&self) -> String {
        format!(
            "flags={};skill={};lightning={};finale={};dismissed={}",
            self.campaign.flags,
            self.campaign.skill,
            self.lightning_end as i32,
            self.finale_started,
            self.finale_dismissed
        )
    }

    pub fn restore(&mut self, saved: &str) -> Result<(), String> {
        let parts: std::collections::HashMap<String, String> = saved
            .split(';')
            .filter_map(|kv| {
                let mut it = kv.split('=');
                Some((it.next()?.to_string(), it.next()?.to_string()))
            })
            .collect();
        if !parts.contains_key("flags") {
            return Err("missing flags".to_string());
        }
        self.campaign.flags = parts["flags"].parse().unwrap_or(0);
        self.campaign.skill = parts.get("skill").and_then(|v| v.parse().ok()).unwrap_or(1);
        self.lightning_end = parts
            .get("lightning")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1) as f64;
        self.finale_started = parts.get("finale").map(|v| v == "true").unwrap_or(false);
        self.finale_dismissed = parts.get("dismissed").map(|v| v == "true").unwrap_or(false);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Live layer (`monsters.ts` `BaseMonster` host-loop wiring).
//
// The named callbacks are registered over `Q1EntityServices` following
// the `q1_base_live` pattern (drivers keyed by token in the shared
// `BaseMonsters` registry; actors without a driver are rejected with
// `Missing Q1 monster controller`).
// ---------------------------------------------------------------------------

/// `BaseMonsterSource` (`monsters.ts`): the creature script that owns a
/// monster controller. Frame/action tables resolve host-side through
/// `q1_monster_frames` / `monsterAction`; this carries the named-callback
/// prefix and the Demon jump-touch gate flag (MG1/MG3 `Demon_JumpTouch`
/// only hurts once `attack_finished` has passed, then holds it 0.5s).
#[derive(Clone, Debug, PartialEq)]
pub struct BaseMonsterSource {
    pub callback_prefix: String,
    pub jump_attack_gate: bool,
}

impl BaseMonsterSource {
    pub fn new(callback_prefix: &str) -> Self {
        Self {
            callback_prefix: callback_prefix.to_string(),
            jump_attack_gate: false,
        }
    }

    pub fn with_jump_gate(mut self) -> Self {
        self.jump_attack_gate = true;
        self
    }

    /// Named callback for a suffix, e.g. `base:monster_frame`.
    pub fn callback(&self, suffix: &str) -> String {
        format!("{}:{suffix}", self.callback_prefix)
    }
}

/// `MonsterServices` (`monsters.ts`): provider-owned hooks `BaseMonster`
/// calls for kill counting, the Hell Knight melee rotation, and the
/// Shub-Niggurath finale. `BaseProviderState` is the base implementation.
pub trait MonsterServices {
    fn count_monster_kill(&mut self, rule: bool) -> bool;
    fn next_hellknight_melee(&mut self) -> &'static str;
    fn finale(&mut self) -> Result<FinaleOutcome, String>;
    fn finish_finale(&mut self, edition_classic: bool) -> FinaleOutcome;
}

impl MonsterServices for BaseProviderState {
    fn count_monster_kill(&mut self, rule: bool) -> bool {
        BaseProviderState::count_monster_kill(self, &[rule])
    }

    fn next_hellknight_melee(&mut self) -> &'static str {
        BaseProviderState::next_hellknight_melee(self)
    }

    fn finale(&mut self) -> Result<FinaleOutcome, String> {
        BaseProviderState::finale(self)
    }

    fn finish_finale(&mut self, edition_classic: bool) -> FinaleOutcome {
        BaseProviderState::finish_finale(self, edition_classic)
    }
}

/// `registerMonsterCallbacks` (`monsters.ts`) live layer: the ten named
/// callbacks (`monster_jump_touch`, `monster_frame`, `monster_route`,
/// `monster_start`, `monster_stand`, `monster_found`, `monster_pain`,
/// `monster_die`, `monster_use`, `boss_awake`) over `Q1EntityServices`.
/// Spawn/think/touch/pain/die dispatch follows the `q1_base_live`
/// pattern: drivers come from the shared `BaseMonsters` registry and
/// actors without a driver are rejected. The registry prefix must match
/// `source.callback_prefix`.
pub fn register_monster_callbacks(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    source: &BaseMonsterSource,
    monsters: std::sync::Arc<std::sync::Mutex<crate::q1_base_live::BaseMonsters>>,
) -> Result<(), String> {
    let prefix = monsters.lock().unwrap().prefix.clone();
    if prefix != source.callback_prefix {
        return Err(format!(
            "Monster callback prefix mismatch: registry {prefix}, source {}",
            source.callback_prefix
        ));
    }
    crate::q1_base_live::register_base_monster_callbacks(game, monsters)
}

/// `setMonsterRoute` (`monsters.ts`) live layer: pause the monster until
/// `pause_until`, run its `{prefix}:monster_route` named action, then
/// face `goal` (when set). Error strings mirror the TS `throw`s.
pub fn set_monster_route(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    goal: Option<u64>,
    pause_until: f64,
) -> Result<(), String> {
    let classname = game.classname(token);
    let has_state = game
        .entity(token)
        .map(|e| e.monster_species.is_some())
        .unwrap_or(false);
    if !has_state {
        return Err(format!("Missing saved monster state: {classname}"));
    }
    let prefix = game
        .entity(token)
        .and_then(|e| e.fields.get("source.monsterCallbackPrefix").cloned());
    let Some(prefix) = prefix else {
        return Err(format!("Monster {classname} has no source controller"));
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pause_until = f(pause_until);
    }
    let route = format!("{prefix}:monster_route");
    let handler = game.named.action_handler(&route)?;
    handler(game, token)?;
    if let Some(goal) = goal {
        // TS faces the goal only when its body exists.
        if let Some(target) = game.entity(goal).map(|e| e.origin) {
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let delta = [
                f(target[0] - origin[0]),
                f(target[1] - origin[1]),
                f(target[2] - origin[2]),
            ];
            let yaw = crate::q1_types::yaw_for(delta);
            if let Some(actor) = game.entity_mut(token) {
                actor.ideal_yaw = yaw;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live provider layer (`provider.ts` `Q1Base` registration).
//
// Composition over the existing live homes (no duplicated bodies):
// player extension + map/character/lightning-finale callbacks +
// remaining spawns. Do not also call `register_q1_base_live` for the
// same names (duplicate registrations error, as in TS). Host
// remainders: provider WeakMap lookup, `Q1Creatures` species/clone,
// spawn/rules/electrode checkpoint halves, finale intermission bodies.
// ---------------------------------------------------------------------------

/// `Q1_BASE_CLASSNAMES` (`provider.ts`): base species classnames plus the
/// full remaining-map list. `BaseProviderState::base_classnames` keeps
/// the kernel subset with representative map names; this is the
/// TS-exact list.
pub fn q1_base_classnames() -> Vec<String> {
    let mut out: Vec<String> = crate::q1_species::BASE_SPECIES
        .iter()
        .flat_map(|spec| spec.classnames.iter().map(|c| c.to_string()))
        .collect::<Vec<_>>();
    for classname in crate::q1_map_entities::REMAINING_MAP_CLASSNAMES {
        out.push(classname.to_string());
    }
    out
}

/// Attach half of the `q1:base-level-stats` player extension
/// (`provider.ts`): the `PlayerExtension` hook is a plain fn without
/// capture, so it resets the actor-field ledger (`base.levelStats*`);
/// `Q1Base::reset_player` resets the `Q1LevelRulesState` table.
fn base_level_stats_attach(game: &mut crate::q1_entity_services::Q1EntityServices, player: u64) {
    if let Some(actor) = game.entity_mut(player) {
        actor
            .fields
            .insert("base.levelStats".to_string(), "0".to_string());
        actor
            .fields
            .insert("base.levelStats.axe".to_string(), "0".to_string());
        actor
            .fields
            .insert("base.levelStats.damage".to_string(), "0".to_string());
    }
}

/// `Q1BaseOptions` (`provider.ts`). `campaign`/`registered`/
/// `official_campaign` default as TS (`Q1CampaignState(0, skill)`,
/// `true`, the host campaign); the hook bools mirror the option
/// closures. `same_level`/`player_exited` are stored for parity
/// (unread by `Q1Base`, as in TS).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q1BaseOptions {
    pub campaign: Option<CampaignState>,
    pub registered: Option<bool>,
    pub official_campaign: Option<bool>,
    pub finale_finished: bool,
    pub finish_campaign: bool,
    pub same_level: bool,
    pub player_exited: bool,
}

/// Live `Q1Base` provider (`provider.ts`): owns the kernel provider
/// state plus the `Q1LevelRules` / `Q1SpawnSelector` tables (host
/// constructor seams in Rust). The campaign binding lives in
/// `provider.campaign` (single owner).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Base {
    pub provider: BaseProviderState,
    pub level_rules: crate::q1_rules::Q1LevelRulesState,
    pub spawn_selector: crate::q1_rules::Q1SpawnSelectorState,
    pub registered: bool,
    pub official_campaign: bool,
    pub finale_finished: bool,
    pub finish_campaign: bool,
    pub same_level: bool,
    pub player_exited: bool,
}

impl Q1Base {
    /// `new Q1Base(game, options)` (`provider.ts`): campaign default
    /// carries the game skill (`Q1CampaignState(0, skill)`).
    pub fn new(game_skill: i32, options: Q1BaseOptions) -> Self {
        let registered = options.registered.unwrap_or(true);
        let official_campaign = options.official_campaign.unwrap_or(true);
        let mut provider = BaseProviderState::new(game_skill);
        if let Some(campaign) = options.campaign {
            provider.campaign = campaign;
        }
        let mut level_rules = crate::q1_rules::Q1LevelRulesState::new();
        level_rules.registered = registered;
        level_rules.official_campaign = official_campaign;
        Self {
            provider,
            level_rules,
            spawn_selector: crate::q1_rules::Q1SpawnSelectorState::new(),
            registered,
            official_campaign,
            finale_finished: options.finale_finished,
            finish_campaign: options.finish_campaign,
            same_level: options.same_level,
            player_exited: options.player_exited,
        }
    }

    /// Campaign binding (`provider.ts` `campaign`).
    pub fn campaign(&self) -> &CampaignState {
        &self.provider.campaign
    }

    /// Mutable campaign binding.
    pub fn campaign_mut(&mut self) -> &mut CampaignState {
        &mut self.provider.campaign
    }

    /// Constructor registrations (`provider.ts` `Q1Base`): level-stats
    /// player extension, map + character callbacks, lightning/finale
    /// named callbacks, remaining spawns. Species tables and the state
    /// extension stay host-owned (no `Q1EntityServices` home).
    pub fn register(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
    ) -> Result<(), String> {
        game.register_player_extension(
            crate::q1_extensions::PlayerExtension::new("q1:base-level-stats")
                .with_attach(base_level_stats_attach),
        )?;
        crate::q1_base_live::register_map_callbacks(game)?;
        crate::q1_boss_live::register_character_callbacks(game)?;
        crate::q1_base_live::register_lightning_finale_callbacks(game)?;
        for classname in crate::q1_map_entities::REMAINING_MAP_CLASSNAMES {
            game.register_spawn(
                classname,
                std::sync::Arc::new(crate::q1_base_live::spawn_remaining_map_actor),
            )?;
        }
        Ok(())
    }

    /// `levelRules.resetPlayer` (`provider.ts` player extension).
    pub fn reset_player(&mut self, player: u64) {
        self.level_rules.reset_player(player);
    }

    /// `Q1Base::nextHellKnightMelee` (`provider.ts`).
    pub fn next_hellknight_melee(&mut self) -> &'static str {
        self.provider.next_hellknight_melee()
    }

    /// `Q1Base::registerKillCountRule` (`provider.ts`).
    pub fn register_kill_count_rule(&mut self, id: &str) -> Result<(), String> {
        self.provider.register_kill_count_rule(id)
    }

    /// `Q1Base::countMonsterKill` (`provider.ts`).
    pub fn count_monster_kill(&self, rule_results: &[bool]) -> bool {
        self.provider.count_monster_kill(rule_results)
    }

    /// `Q1Base::spawnLightning` (`provider.ts`): the entity uses
    /// `base:lightning_use`.
    pub fn spawn_lightning(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        token: u64,
    ) {
        if let Some(actor) = game.entity_mut(token) {
            actor.use_ = Some("base:lightning_use".to_string());
        }
    }

    /// `Q1Base::finale` (Shub death). Kernel half; the intermission
    /// bodies/timer live host-side (finale callbacks carry the timer
    /// half in `q1_base_live`).
    pub fn finale(&mut self) -> Result<FinaleOutcome, String> {
        self.provider.finale()
    }

    /// `Q1Base::finishFinale` (`provider.ts`).
    pub fn finish_finale(&self, edition_classic: bool) -> FinaleOutcome {
        self.provider.finish_finale(edition_classic)
    }

    /// `Q1Base::dismissFinale` (`provider.ts`).
    pub fn dismiss_finale(&mut self) {
        self.provider.dismiss_finale();
    }

    /// `Q1Base::resetFinale` (`provider.ts`): clears the dismissed latch.
    pub fn reset_finale(&mut self) {
        self.provider.finale_dismissed = false;
    }

    /// `Q1Base::hasFinishedFinale` (`provider.ts`): latches the dismiss
    /// when the finale is finished (option hook or kernel flag).
    pub fn has_finished_finale(&mut self) -> bool {
        if !self.provider.finale_dismissed
            && (self.finale_finished || self.provider.finale_finished_flag)
        {
            self.provider.finale_dismissed = true;
        }
        self.provider.finale_dismissed
    }

    /// `Q1Base::capture` (`provider.ts`): provider half; spawn/rules/
    /// electrode/creature halves are host-held.
    pub fn capture(&self) -> String {
        self.provider.capture()
    }

    /// `Q1Base::restore` (`provider.ts`): provider half.
    pub fn restore(&mut self, saved: &str) -> Result<(), String> {
        self.provider.restore(saved)
    }
}

impl Default for Q1Base {
    fn default() -> Self {
        Self::new(1, Q1BaseOptions::default())
    }
}

/// `registerQ1Base` (`provider.ts`): construct + register.
pub fn register_q1_base(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    options: Q1BaseOptions,
) -> Result<Q1Base, String> {
    let skill = game.skill;
    let base = Q1Base::new(skill, options);
    base.register(game)?;
    Ok(base)
}

/// `q1:base` checkpoint binding (`provider.ts` `registerStateExtension`).
/// `Q1EntityServices` has no state-extension registry, so enrollment is
/// host-owned; this borrows the shared `Q1StateExtension` trait and
/// delegates to the kernel capture/restore. The spawn/rules/electrode/
/// creature halves and entity clone stay host-held.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1BaseStateExtension {
    pub state: BaseProviderState,
}

impl Q1BaseStateExtension {
    pub fn new(state: BaseProviderState) -> Self {
        Self { state }
    }
}

impl crate::q1_audit_port::Q1StateExtension for Q1BaseStateExtension {
    fn id(&self) -> &str {
        "q1:base"
    }

    fn capture(&self) -> Vec<u8> {
        self.state.capture().into_bytes()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), String> {
        let saved = std::str::from_utf8(bytes)
            .map_err(|_| "Q1 base state extension is not UTF-8".to_string())?;
        self.state.restore(saved)
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn shub_finish_finale_spawns_50_gibs() {
        let state = BaseProviderState::new(1);
        let outcome = state.finish_finale(false);
        assert_eq!(outcome.gib_count, 50);
    }
}
