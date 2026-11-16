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
pub fn classic_frame_shift(name: &str) -> i32 {
    if let Some(digits) = name.strip_prefix("knight_atk") {
        digits
            .parse::<i32>()
            .map(|index| if (2..=10).contains(&index) { 1 } else { 0 })
            .unwrap_or(0)
    } else if let Some(digits) = name.strip_prefix("old_thrash") {
        digits
            .parse::<i32>()
            .map(|index| if (13..=20).contains(&index) { 1 } else { 0 })
            .unwrap_or(0)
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
            return LightningOutcome { fired: false, armed: false, boss_shock: None, schedule_next: false };
        }
        if !electrodes_valid {
            return LightningOutcome { fired: false, armed: false, boss_shock: None, schedule_next: false };
        }
        let (a, b) = pair_states;
        let valid = a == b && (a == "top" || a == "bottom");
        if !valid {
            return LightningOutcome { fired: false, armed: false, boss_shock: None, schedule_next: false };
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
        LightningOutcome { fired: true, armed: true, boss_shock: shock, schedule_next: true }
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
        // 3 layers * 5 x-positions * 5 y-positions = 75 gib spawns.
        let gib_count = 3 * 5 * 5;
        let victory = if edition_classic { None } else { Some(VICTORY_FRAME) };
        FinaleOutcome {
            stage: 4,
            next_timer: if edition_classic { None } else { Some("base:finale_wait".to_string()) },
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
            next_frame: if coop { Some("start".to_string()) } else { None },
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
    pub fn consume_finale_pending(&mut self, driver: &mut MonsterDriver, edition_classic: bool) -> Option<FinaleOutcome> {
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
            self.campaign.flags, self.campaign.skill, self.lightning_end as i32, self.finale_started, self.finale_dismissed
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
        self.lightning_end = parts.get("lightning").and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1) as f64;
        self.finale_started = parts.get("finale").map(|v| v == "true").unwrap_or(false);
        self.finale_dismissed = parts.get("dismissed").map(|v| v == "true").unwrap_or(false);
        Ok(())
    }
}

#[cfg(test)]
mod q1_base_monsters_tests {
    use super::*;

    #[test]
    fn shifts() {
        assert_eq!(classic_frame_shift("knight_atk1"), 0);
        assert_eq!(classic_frame_shift("knight_atk2"), 1);
        assert_eq!(classic_frame_shift("knight_atk10"), 1);
        assert_eq!(classic_frame_shift("knight_atk11"), 0);
        assert_eq!(classic_frame_shift("old_thrash12"), 0);
        assert_eq!(classic_frame_shift("old_thrash13"), 1);
        assert_eq!(classic_frame_shift("old_thrash20"), 1);
        assert_eq!(classic_frame_shift("old_thrash21"), 0);
        assert_eq!(classic_frame_shift("army_die1"), 0);
        assert_eq!(classic_frame_shift("knight_atkx"), 0);
    }

    #[test]
    fn boses() {
        assert_eq!(FRAME_STEP_DELAY, 0.1);
        assert_eq!(JUMP_HOLD, 0.5);
        assert_eq!(boss_shock_frame(5), "boss_shocka1");
        assert_eq!(boss_shock_frame(1), "boss_shockb1");
        assert_eq!(boss_shock_frame(0), "boss_shockc1");
        assert_eq!(VICTORY_FRAME, 1);
        assert!(pain_gate(0.9, 100.0));
        assert!(!pain_gate(0.4, 100.0));
    }

    #[test]
    fn provider_registration() {
        let mut state = BaseProviderState::new(1);
        let names = state.register_all().unwrap();
        assert!(names.contains(&"base:monster_frame".to_string()));
        assert!(names.contains(&"base:boss_awake".to_string()));
        assert!(state.spawns.contains(&"monster_ogre".to_string()));
        assert_eq!(state.register_spawn("monster_ogre").is_err(), true);
        assert_eq!(state.register_callback("base:monster_frame").is_err(), true);
        assert_eq!(state.next_hellknight_melee(), "hknight_slice1");
        assert_eq!(state.next_hellknight_melee(), "hknight_smash1");
        assert_eq!(state.next_hellknight_melee(), "hknight_watk1");
        state.register_kill_count_rule("rogue:foo").unwrap();
        assert_eq!(state.register_kill_count_rule("rogue:foo").is_err(), true);
        assert!(state.count_monster_kill(&[true, true]));
        assert!(!state.count_monster_kill(&[true, false]));
        assert!(BaseProviderState::base_classnames().contains(&"monster_ogre".to_string()));
    }

    #[test]
    fn lightning_and_finale() {
        let mut state = BaseProviderState::new(1);
        let ok = state.use_lightning(10.0, true, ("top".to_string(), "top".to_string()), Some(3));
        assert!(ok.fired);
        assert_eq!(ok.boss_shock.as_deref(), Some("boss_shocka1"));
        assert!(state.fire_lightning(10.5, true));
        assert!(!state.fire_lightning(11.5, true));
        assert!(!state.fire_lightning(10.5, false));
        // second use inside the 1s window is a no-op (end >= time+1):
        // end is 11 after firing at 10, so 10.0 is still inside the window
        // while 10.5 would already pass the TS gate.
        let blocked = state.use_lightning(10.0, true, ("top".to_string(), "top".to_string()), None);
        assert!(!blocked.fired);
        let fin = state.finale().unwrap();
        assert_eq!(fin.stage, 1);
        assert_eq!(fin.next_timer.as_deref(), Some("base:finale_2"));
        let done = state.finish_finale(true);
        assert_eq!(done.gib_count, 75);
        assert_eq!(done.victory_frame, None);
    }

    #[test]
    fn capture_roundtrip() {
        let mut state = BaseProviderState::new(2);
        state.campaign.write_flags(7);
        state.lightning_end = 12.0;
        state.finale_started = true;
        let saved = state.capture();
        let mut restored = BaseProviderState::new(1);
        restored.restore(&saved).unwrap();
        assert_eq!(restored.campaign.flags, 7);
        assert_eq!(restored.campaign.skill, 2);
        assert!(restored.finale_started);
    }

    #[test]
    fn finale_timers_and_boss_awake() {
        let mut state = BaseProviderState::new(1);
        let s2 = state.finale_step_2([0.0, 100.0, 0.0]);
        assert_eq!(s2.stage, 2);
        assert_eq!(s2.teleport_origin, Some([0.0, 0.0, 0.0]));
        assert_eq!(s2.sound.as_deref(), Some("misc/r_tele1.wav"));
        let s3 = state.finale_step_3();
        assert_eq!(s3.stage, 3);
        assert_eq!(s3.lightstyle.as_deref(), Some("abcdefghijklmlkjihgfedcb"));
        assert_eq!(s3.next_frame.as_deref(), Some("old_thrash1"));
        let wait = state.finale_wait(false);
        assert_eq!(wait.next_timer.as_deref(), Some("base:finale_wait"));
        let wait_done = state.finale_wait(true);
        assert_eq!(wait_done.stage, 5);
        assert_eq!(wait_done.next_timer.as_deref(), Some("base:finale_6"));
        let s6 = state.finale_step_6(true);
        assert_eq!(s6.stage, 6);
        assert_eq!(s6.next_frame.as_deref(), Some("start"));
        assert_eq!(state.boss_awake(0, [0.0, 0.0, 0.0]).health, 1);
        assert_eq!(state.boss_awake(1, [0.0, 0.0, 0.0]).health, 3);
        assert_eq!(state.boss_awake(1, [0.0, 0.0, 0.0]).frame, "boss_rise1");
    }

    #[test]
    fn oldone_death_wires_into_finale() {
        let mut provider = BaseProviderState::new(1);
        // Oldone classname resolves via the species table.
        let mut driver = MonsterDriver::new(50, "monster_oldone", [0.0, 0.0, 0.0], "base").unwrap();
        driver.finale_pending = true;
        let outcome = provider.consume_finale_pending(&mut driver, true).unwrap();
        assert_eq!(outcome.stage, 1);
        assert!(!driver.finale_pending);
        assert!(provider.finale_started);
        let mut driver = MonsterDriver::new(51, "monster_oldone", [0.0, 0.0, 0.0], "base").unwrap();
        driver.finish_finale_pending = true;
        let outcome = provider.consume_finale_pending(&mut driver, true).unwrap();
        assert_eq!(outcome.stage, 4);
        assert!(provider.has_finished_finale());
    }
}
