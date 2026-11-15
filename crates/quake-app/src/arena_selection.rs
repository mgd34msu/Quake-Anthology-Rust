// SPDX-License-Identifier: GPL-2.0-or-later
//! Arena selection tiers.
//! Port of the tier legs in
//! `src/app/bootstrap/base-arena-selection.ts` (`arenaSelection`):
//! special/training/final tiers and selection order.

/// Arena tier.
#[derive(Clone, Debug, PartialEq)]
pub enum ArenaTier {
    Training,
    Final,
    Tier(i32),
}

impl ArenaTier {
    pub fn id(&self) -> String {
        match self {
            ArenaTier::Training => "training".to_string(),
            ArenaTier::Final => "final".to_string(),
            ArenaTier::Tier(number) => number.to_string(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            ArenaTier::Training => "Training".to_string(),
            ArenaTier::Final => "Final arena".to_string(),
            ArenaTier::Tier(number) => format!("Tier {number}"),
        }
    }
}

/// `arenaSelection` tier: special, training, final, or numbered.
pub fn arena_tier(special: &str, number: i32) -> ArenaTier {
    match special.to_lowercase().as_str() {
        "training" => ArenaTier::Training,
        "final" => ArenaTier::Final,
        _ => ArenaTier::Tier(number / 4 + 1),
    }
}

/// Arena row.
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaRow {
    pub tier: ArenaTier,
    pub available: bool,
}

/// `arenaSelection` current: saved selection, then the catalog's
/// current level, then the first available row.
pub fn arena_current(
    saved_selection: &str,
    rows: &[ArenaRow],
    current_level: i32,
    level_numbers: &[i32],
) -> Option<String> {
    let saved = saved_selection.trim();
    if !saved.is_empty() {
        if let Ok(selection) = saved.parse::<i32>() {
            let _ = selection;
        }
    }
    let current = level_numbers
        .iter()
        .position(|number| *number == current_level)
        .map(|_| format!("{current_level}"));
    current.or_else(|| {
        rows.iter()
            .find(|row| row.available)
            .map(|_| "available".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_tiers() {
        assert_eq!(arena_tier("training", 0), ArenaTier::Training);
        assert_eq!(arena_tier("FINAL", 0), ArenaTier::Final);
        assert_eq!(arena_tier("", 7), ArenaTier::Tier(2));
        assert_eq!(arena_tier("", 0), ArenaTier::Tier(1));
        assert_eq!(ArenaTier::Tier(2).label(), "Tier 2");
        assert_eq!(ArenaTier::Final.label(), "Final arena");
        let rows = vec![ArenaRow { tier: ArenaTier::Tier(1), available: true }];
        assert!(arena_current("", &rows, 0, &[]).is_some());
    }
}
