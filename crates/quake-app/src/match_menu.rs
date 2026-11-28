// SPDX-License-Identifier: GPL-2.0-or-later
//! Match menu model.
//! Port of `src/ui/library/match.ts` (`registerMatchMenu`):
//! root id, choices, and scroll controls.

/// Menu root.
pub const MATCH_MENU: &str = "menu:application:match";

/// Team choices.
pub const TEAM_CHOICES: &[(&str, &str)] = &[
    ("red", "Red"),
    ("blue", "Blue"),
    ("free", "Free for all"),
    ("spectator", "Spectator"),
];

/// Scroll control ids in order.
pub const SCROLL_CONTROLS: &[&str] = &[
    "ui:match:team",
    "ui:match:join",
    "ui:match:target",
    "ui:match:follow",
    "ui:match:vote",
    "ui:match:callvote",
    "ui:match:yes",
    "ui:match:no",
    "ui:match:bot",
    "ui:match:skill",
    "ui:match:addbot",
    "ui:match:removebot",
];

/// `MatchControls` state.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchControls {
    pub team: String,
    pub target: String,
    pub vote: String,
    pub bot: String,
    pub skill: String,
}

impl Default for MatchControls {
    fn default() -> Self {
        Self {
            team: "red".to_string(),
            target: String::new(),
            vote: "map_restart".to_string(),
            bot: "sarge".to_string(),
            skill: "3".to_string(),
        }
    }
}
