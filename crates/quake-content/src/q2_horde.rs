// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 horde mode.
//! Port of the wave model in
//! `src/content/q2/multiplayer/horde.ts`: wave pools, 15 waves,
//! point classnames, and the monster solid mask. Spawning stays
//! host-bound.

/// Wave pools by tier (base Q2 monster classnames).
pub const WAVE_POOLS: &[&[&str]] = &[
    &["monster_soldier", "monster_soldier", "monster_gunner"],
    &[
        "monster_soldier",
        "monster_infantry",
        "monster_gunner",
        "monster_berserk",
    ],
    &[
        "monster_gunner",
        "monster_infantry",
        "monster_berserk",
        "monster_parasite",
        "monster_flyer",
    ],
    &[
        "monster_infantry",
        "monster_berserk",
        "monster_gladiator",
        "monster_hover",
        "monster_mutant",
    ],
    &[
        "monster_gladiator",
        "monster_tank",
        "monster_medic",
        "monster_brain",
        "monster_mutant",
    ],
];

/// Total waves.
pub const TOTAL_WAVES: usize = 15;

/// `info_monster_start*` point classnames.
pub const POINT_CLASSNAMES: &[&str] = &[
    "info_monster_start",
    "info_monster_start_flying",
    "info_monster_start_ranged",
    "info_monster_start_boss",
];

/// Monster solid contents mask.
pub const MASK_MONSTERSOLID: i32 = 0x2020003;

/// Wave roster by tier: `WAVE_POOLS[min(4, trunc((wave - 1) / 3))]`
/// (`src/content/q2/multiplayer/horde.ts` `tick`). Waves are 1-indexed;
/// wave 0 (pre-first-tick) maps to tier 0 because `trunc(-1/3)` is `-0`.
pub fn wave_pool(wave: usize) -> &'static [&'static str] {
    let tier = ((wave.saturating_sub(1)) / 3).min(WAVE_POOLS.len() - 1);
    WAVE_POOLS[tier]
}

/// `waveQuota()`: `Math.min(4 + wave * 2, 24)` (`horde.ts`).
pub fn wave_quota(wave: usize) -> usize {
    (4 + wave * 2).min(24)
}

/// Saved horde state (`capture` / `restore` in `horde.ts`).
///
/// Monsters are saved as `(slot, generation)` actor ids; the host
/// resolves them on restore and re-acquires manager/point entities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HordeCheckpoint {
    pub wave: usize,
    pub spawned: usize,
    pub intermission: usize,
    pub monsters: Vec<(i32, i32)>,
}

/// Host seam for the live horde tick (`Q2HordeGame` in `horde.ts`).
///
/// The TS source is genuinely host-shaped here (entity iteration,
/// combat reads, traces, spawns, emits, scheduling); only these
/// decisions are abstracted.
pub trait HordeHost {
    /// Whether any `player` entity has positive health.
    fn players_alive(&self) -> bool;
    /// Health of a wave monster, if still tracked (`null` when gone).
    fn monster_health(&self, id: (i32, i32)) -> Option<f64>;
    /// Occupied spawn point (`trace.startSolid || hit.kind == "actor"`).
    fn point_occupied(&self, point: usize) -> bool;
    /// Spawn `classname` at point `point`; returns the monster actor id.
    fn spawn_monster(&mut self, classname: &str, point: usize) -> Option<(i32, i32)>;
    /// `game.host.emit({ kind: "print", ... })` for the completion message.
    fn emit_print(&mut self, text: &str);
}

/// Think scheduling decision (`think` in `horde.ts`): the manager
/// reschedules every 0.5s while `wave <= TOTAL_WAVES`.
pub fn think_reschedules(wave: usize) -> bool {
    wave <= TOTAL_WAVES
}

/// Batch size for one tick: `min(4, quota - spawned, max(0, 12 - alive))`.
pub fn batch_size(quota: usize, spawned: usize, alive: usize) -> usize {
    4usize
        .min(quota.saturating_sub(spawned))
        .min(12usize.saturating_sub(alive))
}

/// Intermission: 10 ticks before advancing a cleared wave.
pub const INTERMISSION_TICKS: usize = 10;
/// Intermission advance due: `++intermissionTicks < 10` returns early,
/// so the 10th cleared tick (ticks + 1 >= 10) advances the wave.
pub fn intermission_due(ticks: usize) -> bool {
    ticks + 1 >= INTERMISSION_TICKS
}

/// Spawn point classnames admitted by `Q2Horde::spawn` (re-export).
pub fn is_point_classname(classname: &str) -> bool {
    POINT_CLASSNAMES.contains(&classname)
}

/// `Q2Horde` live wave state (`horde.ts`).
///
/// `manager` / `points` record which horde entities have been seen;
/// `wave_monsters` tracks live ids and is pruned on each tick.
#[derive(Clone, Debug, Default)]
pub struct Q2Horde {
    pub manager: Option<usize>,
    pub points: Vec<usize>,
    pub wave: usize,
    pub spawned_this_wave: usize,
    pub intermission_ticks: usize,
    pub wave_monsters: Vec<(i32, i32)>,
}

impl Q2Horde {
    pub fn new() -> Self {
        Self::default()
    }

    /// `spawn` admission: `horde_manager` or an `info_monster_start*` point.
    /// Returns the scheduling delay (1s for the manager think) when admitted.
    pub fn spawn(&mut self, point_index: usize, classname: &str) -> Option<f64> {
        if classname == "horde_manager" {
            self.manager = Some(point_index);
            return Some(1.0);
        }
        if is_point_classname(classname) {
            if !self.points.contains(&point_index) {
                self.points.push(point_index);
            }
            return None;
        }
        None
    }

    /// `next_wave` helper kept for the campaign adapter: advance one wave
    /// and reset the per-wave counter. The live `tick` advances past
    /// `TOTAL_WAVES` itself; this helper stops at the last wave.
    pub fn next_wave(&mut self) {
        if self.wave < TOTAL_WAVES {
            self.wave += 1;
            self.spawned_this_wave = 0;
        }
    }

    /// `waveQuota()`: `min(4 + wave * 2, 24)`.
    pub fn quota(&self) -> usize {
        wave_quota(self.wave)
    }

    /// All waves cleared: past the last wave with nothing left to spawn.
    pub fn finished(&self) -> bool {
        self.wave > TOTAL_WAVES
    }

    /// `capture()` (`horde.ts`).
    pub fn capture(&self) -> HordeCheckpoint {
        HordeCheckpoint {
            wave: self.wave,
            spawned: self.spawned_this_wave,
            intermission: self.intermission_ticks,
            monsters: self.wave_monsters.clone(),
        }
    }

    /// `restore()` (`horde.ts`): wave/monsters are restored; the host must
    /// re-acquire manager/point entities from the world state afterwards.
    pub fn restore(&mut self, saved: &HordeCheckpoint) {
        self.wave = saved.wave;
        self.spawned_this_wave = saved.spawned;
        self.intermission_ticks = saved.intermission;
        self.wave_monsters = saved.monsters.clone();
    }

    /// Count live monsters, pruning dead/gone ids (`aliveCount`).
    pub fn alive_count(&mut self, host: &impl HordeHost) -> usize {
        self.wave_monsters.retain(|id| {
            host.monster_health(*id)
                .map_or(false, |health| health > 0.0)
        });
        self.wave_monsters.len()
    }

    /// One manager tick (`tick` in `horde.ts`).
    ///
    /// Guard order: manager seen, points present, not past the last wave,
    /// a player alive. A full quota waits for the field to clear, then
    /// arms a 10-tick intermission before advancing. Otherwise spawns a
    /// batch of up to 4, stopping at the first occupied point.
    pub fn tick(&mut self, host: &mut impl HordeHost) {
        if self.manager.is_none() || self.points.is_empty() || self.wave > TOTAL_WAVES {
            return;
        }
        if !host.players_alive() {
            return;
        }
        let alive = self.alive_count(host);
        if self.spawned_this_wave >= self.quota() {
            if alive > 0 {
                return;
            }
            if !intermission_due(self.intermission_ticks) {
                self.intermission_ticks += 1;
                return;
            }
            self.intermission_ticks = 0;
            self.wave += 1;
            self.spawned_this_wave = 0;
            if self.wave > TOTAL_WAVES {
                host.emit_print("Horde complete: all waves cleared.\n");
            }
            return;
        }
        if self.wave == 0 {
            self.wave = 1;
        }
        let pool = wave_pool(self.wave);
        let batch = batch_size(self.quota(), self.spawned_this_wave, alive);
        let mut spawned = 0usize;
        for index in 0..batch {
            let point = self.points[(self.spawned_this_wave + index) % self.points.len()];
            if host.point_occupied(point) {
                break;
            }
            let classname = pool[(self.spawned_this_wave + index) % pool.len()];
            match host.spawn_monster(classname, point) {
                Some(id) => {
                    self.wave_monsters.push(id);
                    spawned += 1;
                }
                None => break,
            }
        }
        self.spawned_this_wave += spawned;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHost {
        alive: bool,
        health: Vec<((i32, i32), Option<f64>)>,
        occupied: Vec<usize>,
        spawns: Vec<(String, usize)>,
        prints: Vec<String>,
    }

    impl TestHost {
        fn next_id(&self) -> (i32, i32) {
            (100 + self.spawns.len() as i32, 1)
        }
    }

    impl HordeHost for TestHost {
        fn players_alive(&self) -> bool {
            self.alive
        }
        fn monster_health(&self, id: (i32, i32)) -> Option<f64> {
            self.health
                .iter()
                .find(|(key, _)| *key == id)
                .and_then(|(_, health)| *health)
        }
        fn point_occupied(&self, point: usize) -> bool {
            self.occupied.contains(&point)
        }
        fn spawn_monster(&mut self, classname: &str, point: usize) -> Option<(i32, i32)> {
            let id = self.next_id();
            self.spawns.push((classname.to_string(), point));
            Some(id)
        }
        fn emit_print(&mut self, text: &str) {
            self.prints.push(text.to_string());
        }
    }

    #[test]
    fn horde_model() {
        assert_eq!(WAVE_POOLS.len(), 5);
        assert_eq!(TOTAL_WAVES, 15);
        assert_eq!(MASK_MONSTERSOLID, 0x2020003);
        assert_eq!(
            wave_pool(1),
            ["monster_soldier", "monster_soldier", "monster_gunner"]
        );
        assert!(POINT_CLASSNAMES.contains(&"info_monster_start"));
        let mut horde = Q2Horde::new();
        assert_eq!(horde.quota(), 4);
        horde.next_wave();
        assert_eq!(horde.wave, 1);
        assert_eq!(horde.quota(), 6);
        assert!(!horde.finished());
        horde.wave = 15;
        assert_eq!(horde.quota(), 24);
        horde.wave = 16;
        assert!(horde.finished());
    }

    #[test]
    fn quota_and_tier_match_ts() {
        // TS `waveQuota()` is min(4 + wave * 2, 24); the old Rust code
        // returned the pool length, which contradicted horde.ts.
        assert_eq!(wave_quota(0), 4);
        assert_eq!(wave_quota(1), 6);
        assert_eq!(wave_quota(5), 14);
        assert_eq!(wave_quota(10), 24);
        assert_eq!(wave_quota(15), 24);
        // TS tier: min(4, trunc((wave - 1) / 3)) — waves 1-3, 4-6, 7-9, ...
        assert_eq!(wave_pool(2), WAVE_POOLS[0]);
        assert_eq!(wave_pool(3), WAVE_POOLS[0]);
        assert_eq!(wave_pool(4), WAVE_POOLS[1]);
        assert_eq!(wave_pool(6), WAVE_POOLS[1]);
        assert_eq!(wave_pool(7), WAVE_POOLS[2]);
        assert_eq!(wave_pool(10), WAVE_POOLS[3]);
        assert_eq!(wave_pool(13), WAVE_POOLS[4]);
        assert_eq!(wave_pool(15), WAVE_POOLS[4]);
        assert_eq!(batch_size(6, 0, 0), 4);
        assert_eq!(batch_size(6, 5, 0), 1);
        assert_eq!(batch_size(6, 0, 11), 1);
        assert_eq!(batch_size(6, 0, 12), 0);
        assert!(think_reschedules(15));
        assert!(!think_reschedules(16));
        assert!(!intermission_due(8));
        assert!(intermission_due(9));
    }

    #[test]
    fn tick_spawns_and_advances() {
        let mut horde = Q2Horde::new();
        assert_eq!(horde.spawn(0, "horde_manager"), Some(1.0));
        assert_eq!(horde.spawn(1, "info_monster_start"), None);
        assert_eq!(horde.spawn(2, "info_monster_start_flying"), None);
        assert_eq!(horde.spawn(3, "monster_soldier"), None);
        let mut host = TestHost {
            alive: true,
            health: Vec::new(),
            occupied: Vec::new(),
            spawns: Vec::new(),
            prints: Vec::new(),
        };
        horde.tick(&mut host);
        assert_eq!(horde.wave, 1);
        assert_eq!(horde.spawned_this_wave, 4);
        assert_eq!(host.spawns.len(), 4);
        assert_eq!(host.spawns[0].0, "monster_soldier");
        assert_eq!(host.spawns[2].0, "monster_gunner");
        horde.tick(&mut host);
        assert_eq!(horde.spawned_this_wave, 6);
        // One monster still alive blocks the intermission.
        host.health = vec![(horde.wave_monsters[0], Some(50.0))];
        horde.tick(&mut host);
        assert_eq!(horde.wave, 1);
        assert_eq!(horde.intermission_ticks, 0);
        host.health = Vec::new();
        // Cleared field: 10 intermission ticks advance to wave 2.
        for _ in 0..10 {
            horde.tick(&mut host);
        }
        assert_eq!(horde.wave, 2);
        assert_eq!(horde.spawned_this_wave, 0);
        // Occupied point stops the batch.
        host.occupied = vec![1];
        let before = host.spawns.len();
        horde.tick(&mut host);
        assert_eq!(host.spawns.len(), before);
        // No live players: nothing happens.
        host.occupied = Vec::new();
        host.alive = false;
        let before = host.spawns.len();
        horde.tick(&mut host);
        assert_eq!(host.spawns.len(), before);
        // Capture / restore roundtrip.
        let saved = horde.capture();
        let mut restored = Q2Horde::new();
        restored.restore(&saved);
        assert_eq!(restored.capture(), saved);
    }
}
