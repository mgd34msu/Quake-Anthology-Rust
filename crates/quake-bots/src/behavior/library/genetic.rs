// SPDX-License-Identifier: GPL-2.0-or-later
//! Genetic bot selection translated from id Software's
//! `code/botlib/be_ai_gen.c` and `code/game/be_ai_gen.h`.
//! Port of `bots/behavior/library/genetic.ts`.

use crate::behavior::library::weights::{source_unit_random, BotRandom};

const MAX_RANKS: usize = 256;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GeneticSelectionResult {
    Selected {
        parent1: usize,
        parent2: usize,
        child: usize,
    },
    Error {
        reason: &'static str,
    },
}

enum RankSelection {
    Selected(usize),
    UndefinedRandomIndex,
}

/// Rank source: an owned slice, or a request object with callbacks.
pub enum GeneticInput<'a> {
    Slice(&'a [f64]),
    Request {
        count: usize,
        rank: &'a dyn Fn(usize) -> f64,
        write: &'a dyn Fn(&str, usize),
    },
}

fn rank_at(rankings: &[f64], index: usize) -> f64 {
    match rankings.get(index) {
        Some(ranking) => *ranking,
        None => panic!("rank index {index} is outside {} entries", rankings.len()),
    }
}

fn consume_unused_weighted_draw(random: &mut dyn BotRandom, sum: f64) {
    let _ = f(source_unit_random(random) * sum);
}

fn select_rank(rankings: &[f64], random: &mut dyn BotRandom) -> RankSelection {
    let mut sum = 0.0;
    for ranking in rankings {
        if *ranking < 0.0 {
            continue;
        }
        sum = f(sum + ranking);
    }

    if sum > 0.0 {
        // The source computes this threshold but never uses it.
        consume_unused_weighted_draw(random, sum);
        let mut remaining = sum;
        for (index, ranking) in rankings.iter().enumerate() {
            let ranking = *ranking;
            if ranking < 0.0 {
                continue;
            }
            remaining = f(remaining - ranking);
            if remaining <= 0.0 {
                return RankSelection::Selected(index);
            }
        }
    }

    let scaled_index = f(source_unit_random(random) * f(rankings.len() as f64));
    let mut index = scaled_index.trunc() as usize;
    if index == rankings.len() {
        return RankSelection::UndefinedRandomIndex;
    }
    for _ in 0..rankings.len() {
        if rank_at(rankings, index) >= 0.0 {
            return RankSelection::Selected(index);
        }
        index = (index + 1) % rankings.len();
    }
    RankSelection::Selected(0)
}

/// `GeneticParentsAndChildSelection`: two parents by weighted rank,
/// then the child by inverted rank.
pub fn genetic_parents_and_child_selection(
    input: &GeneticInput<'_>,
    random: &mut dyn BotRandom,
    warning: Option<&dyn Fn(&str)>,
) -> GeneticSelectionResult {
    let (count, read_rank, write): (usize, Box<dyn Fn(usize) -> f64>, Box<dyn Fn(&str, usize)>) =
        match input {
            GeneticInput::Slice(ranks) => {
                let ranks = *ranks;
                (
                    ranks.len(),
                    Box::new(move |index| f(rank_at(ranks, index))),
                    Box::new(|_, _| {}),
                )
            }
            GeneticInput::Request { count, rank, write } => (
                *count,
                Box::new(move |index| f(rank(index))),
                Box::new(move |target, value| write(target, value)),
            ),
        };
    if count > MAX_RANKS {
        if let Some(warning) = warning {
            warning("GeneticParentsAndChildSelection: too many bots\n");
        }
        write("child", 0);
        write("parent2", 0);
        write("parent1", 0);
        return GeneticSelectionResult::Error {
            reason: "too-many-ranks",
        };
    }

    let mut valid_count = 0;
    for index in 0..count {
        if read_rank(index) < 0.0 {
            continue;
        }
        valid_count += 1;
    }
    if valid_count < 3 {
        if let Some(warning) = warning {
            warning("GeneticParentsAndChildSelection: too few valid bots\n");
        }
        write("child", 0);
        write("parent2", 0);
        write("parent1", 0);
        return GeneticSelectionResult::Error {
            reason: "too-few-valid-ranks",
        };
    }
    let mut rankings: Vec<f64> = (0..count).map(|index| read_rank(index)).collect();

    let first_parent = match select_rank(&rankings, random) {
        RankSelection::Selected(index) => index,
        RankSelection::UndefinedRandomIndex => {
            return GeneticSelectionResult::Error {
                reason: "undefined-random-index",
            };
        }
    };
    write("parent1", first_parent);
    rankings[first_parent] = -1.0;

    let second_parent = match select_rank(&rankings, random) {
        RankSelection::Selected(index) => index,
        RankSelection::UndefinedRandomIndex => {
            return GeneticSelectionResult::Error {
                reason: "undefined-random-index",
            };
        }
    };
    write("parent2", second_parent);
    rankings[second_parent] = -1.0;

    let mut maximum = 0.0;
    for ranking in &rankings {
        if *ranking < 0.0 {
            continue;
        }
        if *ranking > maximum {
            maximum = *ranking;
        }
    }
    for ranking in rankings.iter_mut() {
        if *ranking < 0.0 {
            continue;
        }
        *ranking = f(maximum - *ranking);
    }

    let child = match select_rank(&rankings, random) {
        RankSelection::Selected(index) => index,
        RankSelection::UndefinedRandomIndex => {
            return GeneticSelectionResult::Error {
                reason: "undefined-random-index",
            };
        }
    };
    write("child", child);
    GeneticSelectionResult::Selected {
        parent1: first_parent,
        parent2: second_parent,
        child,
    }
}

#[cfg(test)]
mod tests;
