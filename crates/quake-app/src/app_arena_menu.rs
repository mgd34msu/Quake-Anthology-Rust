// NEEDS-LIB-REGISTRATION: pub mod app_arena_menu; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Base arena menu live layer.
//! Port of `src/app/bootstrap/base-arena-menu.ts` (`BaseArenaMenus`)
//! plus `src/app/bootstrap/base-arena-select-menu.ts`
//! (`registerArenaSelectionMenu`) and the `arenaSelection` builder
//! from `src/app/bootstrap/base-arena-selection.ts`.
//!
//! The host supplies the progression-backed [`ArenaSelection`], the
//! [`BaseArenaMenuService`] snapshot actions (`play`/`retry`/`next`/
//! `quit`/`reset`) and the UI controller. This module owns menu
//! identity/geometry, difficulty/progress/result definitions and the
//! `update` result-identity diff; button activation is reported as
//! [`ArenaAction`] for the host to dispatch (open/close, service call).

use crate::arena_postgame::ArenaPodiumPlayer;
use crate::base_arena_catalog::{BaseArena, BaseArenaCatalog};
use crate::base_arena_progression::BaseArenaProgression;
use crate::ui_layout::Rect;

/// Progress menu id (`menu:application:arena-progress`).
pub const ARENA_PROGRESS_MENU: &str = "menu:application:arena-progress";
/// Selection menu id (`menu:application:arena-selection`).
pub const ARENA_SELECTION_MENU: &str = "menu:application:arena-selection";
/// Difficulty menu id (`menu:application:arena-skill`).
pub const ARENA_SKILL_MENU: &str = "menu:application:arena-skill";
/// Reset-confirm menu id (`menu:application:arena-reset`).
pub const ARENA_RESET_MENU: &str = "menu:application:arena-reset";
/// Result menu id (`menu:application:arena-result`).
pub const ARENA_RESULT_MENU: &str = "menu:application:arena-result";

/// One menu choice (`{ id, label }` tier row).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaTierChoice {
    pub id: String,
    pub label: String,
}

/// One selectable arena (`ArenaSelectionRow` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaSelectionRow {
    pub arena: BaseArena,
    pub tier: String,
    pub available: bool,
    pub record: String,
}

/// Arena selection snapshot (`ArenaSelection` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaSelection {
    pub tiers: Vec<ArenaTierChoice>,
    pub rows: Vec<ArenaSelectionRow>,
    pub current: Option<String>,
}

/// Build the selection over the catalog/progression (`arenaSelection`).
///
/// Arenas are filtered to specials plus regulars, sorted by `selection`,
/// tiered as training/final/`number / 4 + 1`, labelled by best rank, and
/// currented by saved selection, then current level, then first available.
pub fn arena_selection(
    catalog: &BaseArenaCatalog,
    progress: &BaseArenaProgression,
    saved_selection: &str,
) -> ArenaSelection {
    let mut arenas: Vec<&BaseArena> = catalog
        .arenas
        .iter()
        .filter(|arena| !arena.special.is_empty() || arena.number < catalog.regular_count)
        .collect();
    arenas.sort_by_key(|arena| arena.selection);
    let mut tiers: Vec<ArenaTierChoice> = Vec::new();
    let mut rows: Vec<ArenaSelectionRow> = Vec::new();
    for arena in arenas {
        let special = arena.special.to_lowercase();
        let tier = if special == "training" {
            "training".to_string()
        } else if special == "final" {
            "final".to_string()
        } else {
            format!("{}", (arena.number as f64 / 4.0).trunc() as i64 + 1)
        };
        if !tiers.iter().any(|choice| choice.id == tier) {
            let label = if tier == "training" {
                "Training".to_string()
            } else if tier == "final" {
                "Final arena".to_string()
            } else {
                format!("Tier {tier}")
            };
            tiers.push(ArenaTierChoice { id: tier.clone(), label });
        }
        let (rank, skill) = progress.best(arena.number);
        rows.push(ArenaSelectionRow {
            arena: (*arena).clone(),
            tier,
            available: progress.level_available(arena.number),
            record: if rank == 0 {
                "Not completed".to_string()
            } else {
                format!("Rank {rank} \u{00B7} Skill {skill}")
            },
        });
    }
    let saved = saved_selection.trim();
    let current = if saved.is_empty() {
        None
    } else {
        saved
            .parse::<i64>()
            .ok()
            .and_then(|value| {
                rows.iter()
                    .find(|row| row.available && row.arena.selection == value)
                    .map(|row| row.arena.map.clone())
            })
    }
    .or_else(|| {
        catalog
            .arenas
            .iter()
            .find(|arena| arena.number == progress.current_level())
            .map(|arena| arena.map.clone())
    })
    .or_else(|| rows.iter().find(|row| row.available).map(|row| row.arena.map.clone()));
    ArenaSelection { tiers, rows, current }
}

/// Postgame snapshot the result menu renders (`BaseArenaMenuService.result`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaMenuResult {
    pub rank: i64,
    pub next_level: i64,
    pub podium: Vec<ArenaPodiumPlayer>,
}

/// Service the menus read and act through (`BaseArenaMenuService`).
pub trait BaseArenaMenuService {
    fn selection(&self) -> Option<ArenaSelection>;
    fn skill(&self) -> i64;
    fn play(&mut self, map: &str, skill: i64);
    fn result(&self) -> Option<ArenaMenuResult>;
    fn player_name(&self, client: i64) -> String;
    fn progress(&self) -> Vec<(String, String)>;
    fn retry(&mut self);
    fn next(&mut self);
    fn quit(&mut self);
    fn reset(&mut self);
}

/// Service the selection menu reads and picks through.
pub trait ArenaSelectService {
    fn read(&self) -> Option<ArenaSelection>;
    fn choose(&mut self, map: &str);
}

/// Navigation command for the host (`openMenu` / `closeMenu` / `closeAll`).
#[derive(Clone, Debug, PartialEq)]
pub enum ArenaCommand {
    OpenMenu(String),
    CloseMenu,
    CloseAll,
}

/// Button activation (`activate` in TS) reported to the host.
#[derive(Clone, Debug, PartialEq)]
pub enum ArenaAction {
    NoOp,
    OpenMenu(String),
    CloseMenu,
    Play { map: String, skill: i64 },
    Retry,
    Next,
    Quit,
    Reset,
}

/// One list row (`{ id, cells, image: null, enabled: true }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaListRow {
    pub id: String,
    pub cells: Vec<String>,
}

/// One menu control (`UiControl` subset: button/list/choice rows).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaControl {
    pub id: String,
    pub label: String,
    pub rect: Rect,
    pub row_height: Option<f64>,
    pub rows: Vec<ArenaListRow>,
    pub selected: Option<String>,
    pub choices: Vec<ArenaTierChoice>,
    pub enabled: bool,
    pub action: Option<ArenaAction>,
}

/// One menu definition (`{ id, title, fullScreen, controls }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaMenuDef {
    pub id: String,
    pub title: String,
    pub controls: Vec<ArenaControl>,
}

fn button(id: &str, label: &str, y: f64, action: ArenaAction, enabled: bool) -> ArenaControl {
    ArenaControl {
        id: format!("ui:arena:{id}"),
        label: label.to_string(),
        rect: Rect {
            x: crate::scores::ARENA_BTN_X,
            y,
            width: crate::scores::ARENA_BTN_W,
            height: crate::scores::ARENA_BTN_H,
        },
        row_height: None,
        rows: Vec::new(),
        selected: None,
        choices: Vec::new(),
        enabled,
        action: Some(action),
    }
}

fn select_label(suffix: &str, text: &str, y: f64) -> ArenaControl {
    ArenaControl {
        id: crate::scores::arena_control_id(suffix),
        label: text.to_string(),
        rect: Rect {
            x: crate::scores::ARENA_LABEL_X,
            y,
            width: crate::scores::ARENA_LABEL_W,
            height: crate::scores::ARENA_LABEL_H,
        },
        row_height: None,
        rows: Vec::new(),
        selected: None,
        choices: Vec::new(),
        enabled: false,
        action: Some(ArenaAction::NoOp),
    }
}

/// Selection-menu state (`tier` / `selected` in `base-arena-select-menu.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArenaSelectState {
    pub tier: String,
    pub selected: Option<String>,
}

impl ArenaSelectState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Menu-open reset (`open`: `tier = ""; selected = null`).
    pub fn reset(&mut self) {
        self.tier.clear();
        self.selected = None;
    }

    /// Tier fallback (`selection.rows.find(map === current)?.tier ??
    /// selection.tiers[0]?.id ?? ""` when `tier` left the table).
    pub fn normalize(&mut self, selection: Option<&ArenaSelection>) {
        let Some(selection) = selection else { return };
        if !selection.tiers.iter().any(|choice| choice.id == self.tier) {
            self.tier = selection
                .rows
                .iter()
                .find(|row| Some(row.arena.map.clone()) == selection.current)
                .map(|row| row.tier.clone())
                .or_else(|| selection.tiers.first().map(|choice| choice.id.clone()))
                .unwrap_or_default();
        }
        let rows: Vec<&ArenaSelectionRow> = selection
            .rows
            .iter()
            .filter(|row| row.tier == self.tier)
            .collect();
        let known = rows.iter().any(|row| self.selected.as_deref() == Some(row.arena.map.as_str()));
        if !known {
            self.selected = rows
                .iter()
                .find(|row| Some(row.arena.map.clone()) == selection.current)
                .map(|row| row.arena.map.clone())
                .or_else(|| rows.first().map(|row| row.arena.map.clone()));
        }
    }

    pub fn current_row<'a>(&self, selection: &'a ArenaSelection) -> Option<&'a ArenaSelectionRow> {
        selection.rows.iter().find(|row| row.arena.map == self.selected.clone().unwrap_or_default())
    }

    pub fn filtered_rows<'a>(&self, selection: &'a ArenaSelection) -> Vec<&'a ArenaSelectionRow> {
        selection.rows.iter().filter(|row| row.tier == self.tier).collect()
    }

    pub fn select_tier(&mut self, value: &str) {
        self.tier = value.to_string();
        self.selected = None;
    }

    pub fn select_row(&mut self, value: &str) {
        self.selected = Some(value.to_string());
    }

    /// `choose`: only available rows pick (`choose` in TS).
    pub fn pick(&self, selection: &ArenaSelection) -> Option<String> {
        self.current_row(selection)
            .filter(|row| row.available)
            .map(|row| row.arena.map.clone())
    }

    pub fn opponents_label(current: Option<&ArenaSelectionRow>) -> String {
        match current {
            None => "No single-player arenas are available.".to_string(),
            Some(row) => {
                let bots = row.arena.bots.join(", ");
                let times = if bots.is_empty() { "None" } else { bots.as_str() };
                format!("Opponents: {times}")
            }
        }
    }

    pub fn limits_label(current: Option<&ArenaSelectionRow>) -> String {
        match current {
            None => String::new(),
            Some(row) => {
                let mut parts = Vec::new();
                if row.arena.frag_limit > 0 {
                    parts.push(format!("{} frags", row.arena.frag_limit));
                }
                if row.arena.time_limit > 0 {
                    parts.push(format!("{} minutes", row.arena.time_limit));
                }
                parts.join(" \u{00B7} ")
            }
        }
    }

    pub fn play_label(current: Option<&ArenaSelectionRow>) -> String {
        match current {
            Some(row) if !row.available => "Win the preceding tier to unlock".to_string(),
            _ => "Choose difficulty".to_string(),
        }
    }
}

/// Difficulty table (`difficulties` in `base-arena-menu.ts`).
pub fn difficulties() -> Vec<(i64, &'static str)> {
    crate::scores::ARENA_DIFFICULTIES.iter().copied().collect()
}

/// Difficulty label with `"> "` prefix on the current skill.
pub fn difficulty_button_label(skill: i64, current: i64) -> Option<String> {
    let label = crate::scores::arena_difficulty_label(skill)?;
    if skill == current {
        Some(format!("> {label}"))
    } else {
        Some(label.to_string())
    }
}

/// Menu owner (`BaseArenaMenus` in TS).
pub struct ArenaMenus<S> {
    service: S,
    selected_map: Option<String>,
    shown: Option<String>,
    select_state: ArenaSelectState,
}

impl<S: BaseArenaMenuService> ArenaMenus<S> {
    pub fn new(service: S) -> Self {
        Self {
            service,
            selected_map: None,
            shown: None,
            select_state: ArenaSelectState::new(),
        }
    }

    pub fn service(&self) -> &S {
        &self.service
    }

    pub fn service_mut(&mut self) -> &mut S {
        &mut self.service
    }

    pub fn select_state(&self) -> &ArenaSelectState {
        &self.select_state
    }

    pub fn select_state_mut(&mut self) -> &mut ArenaSelectState {
        &mut self.select_state
    }

    /// Arena pick (`service.choose(map)` then open the difficulty menu).
    pub fn choose_arena(&mut self, map: &str) -> ArenaCommand {
        self.selected_map = Some(map.to_string());
        ArenaCommand::OpenMenu(ARENA_SKILL_MENU.to_string())
    }

    /// Result diff (`update` in TS): `JSON.stringify([result, podium])`.
    pub fn update(&mut self) -> Vec<ArenaCommand> {
        let Some(result) = self.service.result() else {
            self.shown = None;
            return Vec::new();
        };
        let identity = format!("rank={} next={} podium={:?}", result.rank, result.next_level, result.podium);
        if self.shown.as_deref() == Some(identity.as_str()) {
            return Vec::new();
        }
        self.shown = Some(identity);
        vec![ArenaCommand::CloseAll, ArenaCommand::OpenMenu(ARENA_RESULT_MENU.to_string())]
    }

    /// Unregister (TS `close` disposes the five registrations).
    pub fn close(&mut self) {
        self.shown = None;
        self.selected_map = None;
        self.select_state.reset();
    }

    /// Execute one button action against the service.
    pub fn dispatch(&mut self, action: &ArenaAction) -> Option<ArenaCommand> {
        match action {
            ArenaAction::NoOp => None,
            ArenaAction::OpenMenu(id) => Some(ArenaCommand::OpenMenu(id.clone())),
            ArenaAction::CloseMenu => Some(ArenaCommand::CloseMenu),
            ArenaAction::Play { map, skill } => {
                self.service.play(map, *skill);
                None
            }
            ArenaAction::Retry => {
                self.service.retry();
                None
            }
            ArenaAction::Next => {
                self.service.next();
                None
            }
            ArenaAction::Quit => {
                self.service.quit();
                None
            }
            ArenaAction::Reset => {
                self.service.reset();
                Some(ArenaCommand::CloseMenu)
            }
        }
    }

    /// Difficulty menu (`service.play(selectedMap, skill)` per row).
    pub fn difficulty_menu(&self) -> ArenaMenuDef {
        let current = self.service.skill();
        let mut controls = Vec::new();
        for (index, (skill, _label)) in difficulties().into_iter().enumerate() {
            let label = difficulty_button_label(skill, current).unwrap_or_default();
            let action = match &self.selected_map {
                Some(map) => ArenaAction::Play { map: map.clone(), skill },
                None => ArenaAction::NoOp,
            };
            controls.push(button(
                &format!("skill:{skill}"),
                &label,
                108.0 + index as f64 * 44.0,
                action,
                true,
            ));
        }
        controls.push(button("skill-back", "Back", 420.0, ArenaAction::CloseMenu, true));
        ArenaMenuDef { id: ARENA_SKILL_MENU.to_string(), title: "Difficulty".to_string(), controls }
    }

    /// Progress menu (`menu:application:arena-progress`).
    pub fn progress_menu(&self) -> ArenaMenuDef {
        let rows = self
            .service
            .progress()
            .into_iter()
            .enumerate()
            .map(|(index, (label, value))| ArenaListRow { id: index.to_string(), cells: vec![label, value] })
            .collect::<Vec<_>>();
        let mut controls = vec![ArenaControl {
            id: "ui:arena:progress".to_string(),
            label: "Progress and awards".to_string(),
            rect: Rect { x: 48.0, y: 96.0, width: 544.0, height: 231.0 },
            row_height: Some(33.0),
            rows,
            selected: None,
            choices: Vec::new(),
            enabled: true,
            action: None,
        }];
        controls.push(button("select", "Choose an arena", 336.0, ArenaAction::OpenMenu(ARENA_SELECTION_MENU.to_string()), true));
        controls.push(button("reset", "Reset progress...", 376.0, ArenaAction::OpenMenu(ARENA_RESET_MENU.to_string()), true));
        controls.push(button("back", "Back", 424.0, ArenaAction::CloseMenu, true));
        ArenaMenuDef { id: ARENA_PROGRESS_MENU.to_string(), title: "Arena progress".to_string(), controls }
    }

    /// Reset-confirm menu.
    pub fn reset_menu(&self) -> ArenaMenuDef {
        ArenaMenuDef {
            id: ARENA_RESET_MENU.to_string(),
            title: "Reset arena progress and awards?".to_string(),
            controls: vec![
                button("cancel", "Keep progress", 180.0, ArenaAction::CloseMenu, true),
                button("confirm-reset", "Reset progress", 230.0, ArenaAction::Reset, true),
            ],
        }
    }

    /// Result menu (`Victory` on rank 1, else `Match complete`).
    pub fn result_menu(&self) -> ArenaMenuDef {
        let result = self.service.result();
        let title = match &result {
            Some(result) if result.rank == 1 => "Victory",
            _ => "Match complete",
        }
        .to_string();
        let mut controls = Vec::new();
        if let Some(result) = &result {
            for (index, player) in result.podium.iter().enumerate() {
                let label = format!("{}. {}\u{20}\u{20}\u{20}{}", player.rank, self.service.player_name(player.client as i64), player.score);
                controls.push(button(&format!("podium:{index}"), &label, 96.0 + index as f64 * 38.0, ArenaAction::NoOp, false));
            }
        }
        let next_enabled = result.as_ref().is_some_and(|result| result.next_level >= 0);
        controls.push(button("retry", "Retry", 258.0, ArenaAction::Retry, true));
        controls.push(button("next", "Next match", 300.0, ArenaAction::Next, next_enabled));
        controls.push(button("arenas", "Choose an arena", 342.0, ArenaAction::OpenMenu(ARENA_SELECTION_MENU.to_string()), true));
        controls.push(button("awards", "Progress and awards", 384.0, ArenaAction::OpenMenu(ARENA_PROGRESS_MENU.to_string()), true));
        controls.push(button("main", "Main menu", 426.0, ArenaAction::Quit, true));
        ArenaMenuDef { id: ARENA_RESULT_MENU.to_string(), title, controls }
    }

    /// Selection menu definition (normalizes tier/selection like TS).
    pub fn selection_menu(&mut self) -> ArenaMenuDef {
        let selection = self.service.selection();
        self.select_state.normalize(selection.as_ref());
        let filtered: Vec<(String, String, bool, String)> = match &selection {
            Some(selection) => self
                .select_state
                .filtered_rows(selection)
                .into_iter()
                .map(|row| (row.arena.map.clone(), row.arena.title.clone(), row.available, row.record.clone()))
                .collect(),
            None => Vec::new(),
        };
        let current = selection.as_ref().and_then(|selection| self.select_state.current_row(selection));
        let current_owned = current.cloned();
        let mut controls = Vec::new();
        controls.push(ArenaControl {
            id: crate::scores::arena_control_id("tier"),
            label: "Tier".to_string(),
            rect: Rect {
                x: crate::scores::ARENA_LABEL_X,
                y: crate::scores::ARENA_TIER_Y,
                width: crate::scores::ARENA_LABEL_W,
                height: crate::scores::ARENA_TIER_H,
            },
            row_height: None,
            rows: Vec::new(),
            selected: Some(self.select_state.tier.clone()),
            choices: selection.as_ref().map(|selection| selection.tiers.clone()).unwrap_or_default(),
            enabled: selection.is_some(),
            action: None,
        });
        controls.push(ArenaControl {
            id: crate::scores::arena_control_id("arenas"),
            label: "Arenas".to_string(),
            rect: Rect { x: 48.0, y: 124.0, width: 544.0, height: 156.0 },
            row_height: Some(39.0),
            rows: filtered
                .iter()
                .map(|(map, title, available, record)| ArenaListRow {
                    id: map.clone(),
                    cells: vec![title.clone(), if *available { record.clone() } else { "Locked".to_string() }],
                })
                .collect(),
            selected: self.select_state.selected.clone(),
            choices: Vec::new(),
            enabled: !filtered.is_empty(),
            action: None,
        });
        controls.push(select_label("opponents", &ArenaSelectState::opponents_label(current_owned.as_ref()), 286.0));
        controls.push(select_label("limits", &ArenaSelectState::limits_label(current_owned.as_ref()), 318.0));
        let play_enabled = current_owned.as_ref().is_some_and(|row| row.available);
        controls.push(ArenaControl {
            id: crate::scores::arena_control_id("play"),
            label: ArenaSelectState::play_label(current_owned.as_ref()),
            rect: Rect { x: 48.0, y: 352.0, width: 544.0, height: 30.0 },
            row_height: None,
            rows: Vec::new(),
            selected: None,
            choices: Vec::new(),
            enabled: play_enabled,
            action: Some(ArenaAction::OpenMenu(ARENA_SKILL_MENU.to_string())),
        });
        controls.push(ArenaControl {
            id: crate::scores::arena_control_id("back"),
            label: "Back".to_string(),
            rect: Rect { x: 48.0, y: 390.0, width: 544.0, height: 30.0 },
            row_height: None,
            rows: Vec::new(),
            selected: None,
            choices: Vec::new(),
            enabled: true,
            action: Some(ArenaAction::CloseMenu),
        });
        ArenaMenuDef { id: ARENA_SELECTION_MENU.to_string(), title: "Choose an arena".to_string(), controls }
    }
}

/// Label whitespace: TS uses three spaces between rank/name/score.
pub fn podium_label(rank: i64, name: &str, score: i64) -> String {
    format!("{rank}. {name}   {score}")
}
