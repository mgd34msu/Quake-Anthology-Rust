// SPDX-License-Identifier: GPL-2.0-or-later
//! Game prompt paging.
//! Port of `src/app/bootstrap/game-prompt.ts`
//! (`SeatGamePrompt`): four choices per page, numbered labels,
//! and Previous/Next paging.

/// Menu id.
pub const GAME_PROMPT_MENU: &str = "menu:application:prompt";

/// Choices per page.
pub const CHOICES_PER_PAGE: usize = 4;

/// First choice on a page.
pub fn page_first(page: usize) -> usize {
    page * CHOICES_PER_PAGE
}

/// Total pages.
pub fn page_count(choices: usize) -> usize {
    (choices + CHOICES_PER_PAGE - 1) / CHOICES_PER_PAGE
}

/// Numbered label (`"1. Label"`).
pub fn choice_label(index: usize, label: &str) -> String {
    format!("{}. {}", index + 1, label)
}

/// Next-button label.
pub fn next_label(page: usize, choices: usize) -> String {
    format!("Next ({}/{})", page + 1, page_count(choices))
}

/// Has a next page.
pub fn has_next(page: usize, choices: usize) -> bool {
    page_first(page) + CHOICES_PER_PAGE < choices
}

/// Number-key choice index (keys 1..=9).
pub fn key_choice(code: i32) -> Option<usize> {
    if (49..=57).contains(&code) {
        Some((code - 49) as usize)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_paging() {
        assert_eq!(page_first(2), 8);
        assert_eq!(page_count(7), 2);
        assert_eq!(choice_label(0, "Yes"), "1. Yes");
        assert_eq!(next_label(0, 7), "Next (1/2)");
        assert!(has_next(0, 7));
        assert!(!has_next(1, 7));
        assert_eq!(key_choice(49), Some(0));
        assert_eq!(key_choice(57), Some(8));
        assert_eq!(key_choice(48), None);
        assert_eq!(GAME_PROMPT_MENU, "menu:application:prompt");
    }
}
