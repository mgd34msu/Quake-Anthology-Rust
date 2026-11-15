// SPDX-License-Identifier: GPL-2.0-or-later
//! Base arena progression.
//! Port of `src/app/bootstrap/base-arena-progression.ts`
//! (`BaseArenaProgression`).

use quake_core::cvar_info::{set_info_value, InfoDialect, InfoOptions, InfoTarget};
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_core::game_numeric::game_atoi;
use quake_core::info_string::info_value_for_key;

/// Arena progression catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaProgressionCatalog {
    pub regular_levels: i64,
    pub training: Option<i64>,
    pub final_level: Option<i64>,
    pub total_levels: i64,
}

/// One arena result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaResult {
    pub level: i64,
    pub skill: i64,
    pub rank: i64,
    pub accuracy: i64,
    pub impressive: i64,
    pub excellent: i64,
    pub gauntlet: i64,
    pub frags: i64,
    pub perfect: bool,
}

/// One medal award.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaAward {
    pub medal: i64,
    pub amount: i64,
}

/// The outcome of recording a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaProgressionResult {
    pub rank: i64,
    pub completed_tier: i64,
    pub unlocked_movie: Option<i64>,
    pub awards: Vec<ArenaAward>,
    pub next_level: i64,
}

/// Base arena progression over the progression cvars.
pub struct BaseArenaProgression<'a> {
    pub cvars: &'a mut CvarRegistry,
    pub catalog: ArenaProgressionCatalog,
}

impl<'a> BaseArenaProgression<'a> {
    /// Construct and register the progression cvars.
    pub fn new(cvars: &'a mut CvarRegistry, catalog: ArenaProgressionCatalog) -> Result<Self, String> {
        if catalog.regular_levels < 0
            || catalog.regular_levels % 4 != 0
            || catalog.total_levels < catalog.regular_levels
        {
            return Err("Invalid arena progression catalog".to_string());
        }
        for skill in 1..=5 {
            let name = format!("g_spScores{skill}");
            cvars.register(&name, "", CvarFlag::Archive.as_u32());
        }
        cvars.register("g_spAwards", "", CvarFlag::Archive.as_u32());
        cvars.register("g_spVideos", "", CvarFlag::Archive.as_u32());
        Ok(Self { cvars, catalog })
    }

    fn read(&self, name: &str, key: &str) -> i64 {
        let value = self.cvars.get(name).map(|c| c.value).unwrap_or_default();
        game_atoi(&info_value_for_key(&value, key, 1024)) as i64
    }

    fn write(&mut self, name: &str, key: &str, value: i64) -> Result<(), String> {
        let current = self.cvars.get(name).map(|c| c.value).unwrap_or_default();
        let options = InfoOptions {
            dialect: InfoDialect::Q3,
            maximum_length: 1024,
            target: InfoTarget::ClientUserinfo,
            server_high_characters: true,
            print: String::new(),
        };
        let text = set_info_value(&current, key, &value.to_string(), &options)?;
        self.cvars.set(name, &text);
        Ok(())
    }

    /// Best (rank, skill) for a level: the lowest rank 1..=8 across skills.
    pub fn best(&self, level: i64) -> (i64, i64) {
        let mut rank = 0;
        let mut skill = 0;
        for n in 1..=5 {
            let current = self.read(&format!("g_spScores{n}"), &format!("l{level}"));
            if (1..=8).contains(&current) && (rank == 0 || current <= rank) {
                rank = current;
                skill = n;
            }
        }
        (rank, skill)
    }

    /// Awarded count for a medal.
    pub fn award(&self, medal: i64) -> i64 {
        self.read("g_spAwards", &format!("a{medal}"))
    }

    /// Whether a tier movie is unlocked.
    pub fn movie_unlocked(&self, tier: i64) -> bool {
        tier > 0 && self.read("g_spVideos", &format!("tier{tier}")) != 0
    }

    /// The level the player should play next.
    pub fn current_level(&self) -> i64 {
        if let Some(training) = self.catalog.training {
            if self.best(training).0 != 1 {
                return training;
            }
        }
        for level in 0..self.catalog.regular_levels {
            if self.best(level).0 != 1 {
                return level;
            }
        }
        self.catalog.final_level.unwrap_or(-1)
    }

    /// Whether a level is available to play.
    pub fn level_available(&self, level: i64) -> bool {
        if Some(level) == self.catalog.training {
            return true;
        }
        if level < 0 || level >= self.catalog.total_levels {
            return false;
        }
        let current = self.current_level();
        if Some(current) == self.catalog.training {
            return false;
        }
        if current < 0 {
            return true;
        }
        let current_tier = if Some(current) == self.catalog.final_level {
            self.catalog.regular_levels / 4
        } else {
            current / 4
        };
        let tier = if Some(level) == self.catalog.final_level {
            self.catalog.regular_levels / 4
        } else {
            level / 4
        };
        tier <= current_tier
    }

    /// Completed tier for a level (rank 1 on all four levels of the tier).
    pub fn completed_tier(&self, level: i64) -> i64 {
        if Some(level) == self.catalog.training {
            return 0;
        }
        if Some(level) == self.catalog.final_level {
            return self.catalog.regular_levels / 4 + 1;
        }
        if level < 0 || level >= self.catalog.regular_levels {
            return -1;
        }
        let tier = level / 4;
        for n in tier * 4..tier * 4 + 4 {
            if self.best(n).0 != 1 {
                return -1;
            }
        }
        tier + 1
    }

    /// Record a result: best rank, medals, tier completion, movie unlock.
    pub fn record(&mut self, result: &ArenaResult) -> Result<ArenaProgressionResult, String> {
        if result.level < 0
            || result.level >= self.catalog.total_levels
            || !(1..=8).contains(&result.rank)
        {
            return Err("Invalid arena result".to_string());
        }
        let name = format!("g_spScores{}", result.skill);
        let key = format!("l{}", result.level);
        let old = self.read(&name, &key);
        if old == 0 || old > result.rank {
            self.write(&name, &key, result.rank)?;
        }
        let mut awards: Vec<ArenaAward> = Vec::new();
        let grant = |progression: &mut Self, medal: i64, count: i64, display: i64, awards: &mut Vec<ArenaAward>| -> Result<(), String> {
            if count == 0 {
                return Ok(());
            }
            let total = (progression.award(medal) + count) as i32;
            progression.write("g_spAwards", &format!("a{medal}"), total as i64)?;
            if display != 0 {
                awards.push(ArenaAward { medal, amount: display });
            }
            Ok(())
        };
        if result.accuracy >= 50 {
            grant(self, 0, 1, result.accuracy, &mut awards)?;
        }
        grant(self, 1, result.impressive, result.impressive, &mut awards)?;
        grant(self, 2, result.excellent, result.excellent, &mut awards)?;
        grant(self, 3, result.gauntlet, result.gauntlet, &mut awards)?;
        let old_hundreds = self.award(4) / 100;
        grant(self, 4, result.frags, 0, &mut awards)?;
        let hundreds = self.award(4) / 100;
        if hundreds > old_hundreds {
            awards.push(ArenaAward {
                medal: 4,
                amount: hundreds * 100,
            });
        }
        if result.perfect {
            grant(self, 5, 1, 1, &mut awards)?;
        }
        let tier = if result.rank == 1 {
            self.completed_tier(result.level)
        } else {
            -1
        };
        let unlocked_movie = if tier >= 0 && !self.movie_unlocked(tier + 1) {
            Some(tier + 1)
        } else {
            None
        };
        if let Some(movie) = unlocked_movie {
            self.write("g_spVideos", &format!("tier{movie}"), 1)?;
        }
        Ok(ArenaProgressionResult {
            rank: result.rank,
            completed_tier: tier,
            unlocked_movie,
            awards,
            next_level: self.current_level(),
        })
    }

    /// Clear all progression.
    pub fn reset(&mut self) {
        for skill in 1..=5 {
            let name = format!("g_spScores{skill}");
            self.cvars.set(&name, "");
        }
        self.cvars.set("g_spAwards", "");
        self.cvars.set("g_spVideos", "");
    }

    /// Unlock all levels and tier movies.
    pub fn unlock_levels(&mut self) -> Result<(), String> {
        for level in 0..self.catalog.total_levels {
            self.write("g_spScores1", &format!("l{level}"), 1)?;
        }
        for tier in 1..=8 {
            self.write("g_spVideos", &format!("tier{tier}"), 1)?;
        }
        Ok(())
    }

    /// Unlock all medals.
    pub fn unlock_medals(&mut self) -> Result<(), String> {
        for medal in 0..6 {
            self.write("g_spAwards", &format!("a{medal}"), 100)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("test");
        CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        )
    }

    fn catalog() -> ArenaProgressionCatalog {
        ArenaProgressionCatalog {
            regular_levels: 8,
            training: Some(8),
            final_level: Some(9),
            total_levels: 10,
        }
    }

    #[test]
    fn rejects_invalid_catalog() {
        let mut cvars = registry();
        let bad = ArenaProgressionCatalog {
            regular_levels: 7,
            training: None,
            final_level: None,
            total_levels: 10,
        };
        assert!(BaseArenaProgression::new(&mut cvars, bad).is_err());
    }

    #[test]
    fn records_and_reads_best_rank() {
        let mut cvars = registry();
        let mut progression = BaseArenaProgression::new(&mut cvars, catalog()).unwrap();
        let result = progression
            .record(&ArenaResult {
                level: 0,
                skill: 1,
                rank: 2,
                accuracy: 60,
                impressive: 3,
                excellent: 0,
                gauntlet: 0,
                frags: 50,
                perfect: false,
            })
            .unwrap();
        assert_eq!(result.rank, 2);
        assert_eq!(progression.best(0), (2, 1));
        assert_eq!(progression.award(0), 1);
        assert_eq!(progression.award(1), 3);
        assert_eq!(progression.award(4), 50);
        assert!(result.awards.iter().any(|a| a.medal == 0 && a.amount == 60));
        assert!(result.awards.iter().any(|a| a.medal == 1 && a.amount == 3));
    }

    #[test]
    fn current_level_starts_at_training() {
        let mut cvars = registry();
        let progression = BaseArenaProgression::new(&mut cvars, catalog()).unwrap();
        assert_eq!(progression.current_level(), 8);
        assert!(progression.level_available(8));
        assert!(!progression.level_available(0));
    }

    #[test]
    fn completed_tier_needs_rank_one_on_all_four() {
        let mut cvars = registry();
        let mut progression = BaseArenaProgression::new(&mut cvars, catalog()).unwrap();
        for level in 0..4 {
            progression
                .record(&ArenaResult {
                    level,
                    skill: 1,
                    rank: 1,
                    accuracy: 0,
                    impressive: 0,
                    excellent: 0,
                    gauntlet: 0,
                    frags: 0,
                    perfect: false,
                })
                .unwrap();
        }
        assert_eq!(progression.completed_tier(0), 1);
        // completing tier 0 unlocks movie tier 2 (completedTier is 1-based)
        assert!(progression.movie_unlocked(2));
    }

    #[test]
    fn reset_clears_progression() {
        let mut cvars = registry();
        let mut progression = BaseArenaProgression::new(&mut cvars, catalog()).unwrap();
        progression
            .record(&ArenaResult {
                level: 0,
                skill: 1,
                rank: 1,
                accuracy: 0,
                impressive: 0,
                excellent: 0,
                gauntlet: 0,
                frags: 0,
                perfect: false,
            })
            .unwrap();
        progression.reset();
        assert_eq!(progression.best(0), (0, 0));
    }
}
