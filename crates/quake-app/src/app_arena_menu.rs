// SPDX-License-Identifier: GPL-2.0-or-later
//! Base arena menu live layer.
//! Port of `src/app/bootstrap/base-arena-menu.ts` (`BaseArenaMenus`)
//! plus `src/app/bootstrap/base-arena-select-menu.ts`
//! (`registerArenaSelectionMenu`), the `arenaSelection` builder and
//! `readArenaSelection` from
//! `src/app/bootstrap/base-arena-selection.ts`, and the live
//! `baseArenaMenu` service factory in
//! `src/app/bootstrap/application.ts` (skill clamp, `play`
//! validation, winner/movie result polling, progress rows,
//! `retry`/`next`/`quit`/`reset` command plans).
//!
//! The host supplies the progression-backed [`ArenaSelection`], the
//! [`BaseArenaMenuService`] snapshot actions (`play`/`retry`/`next`/
//! `quit`/`reset`) and the UI controller. This module owns menu
//! identity/geometry, difficulty/progress/result definitions and the
//! `update` result-identity diff; button activation is reported as
//! [`ArenaAction`] for the host to dispatch (open/close, service call),
//! and live-service side effects as [`ArenaLiveCommand`] plans.

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::create_identity_owner;
use quake_core::cvars::{CvarArchiveEntry, CvarFlag, CvarRegistry};
use quake_core::settings_store::ConfigStore;

use crate::app_settings_io::{load_cvar_archive, CvarArchiveOwner};
use crate::arena_postgame::ArenaPodiumPlayer;
use crate::base_arena_catalog::{BaseArena, BaseArenaCatalog};
use crate::base_arena_progression::{
    ArenaProgressionCatalog, ArenaProgressionResult, BaseArenaProgression,
};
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
/// Library selection menu id (`menu:library:arena-selection`, the
/// second `registerArenaSelectionMenu` call in `startup-menu.ts`).
pub const LIBRARY_ARENA_SELECTION_MENU: &str = "menu:library:arena-selection";
/// Saved-selection cvar (`ui_spSelection`).
pub const UI_SP_SELECTION_CVAR: &str = "ui_spSelection";
/// Single-player skill cvar (`g_spSkill`).
pub const G_SP_SKILL_CVAR: &str = "g_spSkill";
/// Medal labels in award order (`progress` in `application.ts`).
pub const ARENA_MEDAL_LABELS: [&str; 6] = [
    "Accuracy",
    "Impressive",
    "Excellent",
    "Gauntlet",
    "Frags",
    "Perfect",
];

/// Every menu `BaseArenaMenus` registers, in disposer order:
/// selection, difficulty, progress (the root), reset, result.
pub fn registered_menus() -> [&'static str; 5] {
    [
        ARENA_SELECTION_MENU,
        ARENA_SKILL_MENU,
        ARENA_PROGRESS_MENU,
        ARENA_RESET_MENU,
        ARENA_RESULT_MENU,
    ]
}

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
            tiers.push(ArenaTierChoice {
                id: tier.clone(),
                label,
            });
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
    let saved = js_trim(saved_selection);
    let current = if saved.is_empty() {
        None
    } else {
        let value = saved_selection_number(saved_selection);
        rows.iter()
            .find(|row| row.available && row.arena.selection as f64 == value)
            .map(|row| row.arena.map.clone())
    }
    .or_else(|| {
        catalog
            .arenas
            .iter()
            .find(|arena| arena.number == progress.current_level())
            .map(|arena| arena.map.clone())
    })
    .or_else(|| {
        rows.iter()
            .find(|row| row.available)
            .map(|row| row.arena.map.clone())
    });
    ArenaSelection {
        tiers,
        rows,
        current,
    }
}

/// JS `String.prototype.trim` / `Number` trimming set (WhiteSpace +
/// LineTerminator, including U+FEFF `ZWNBSP`).
fn js_trim(text: &str) -> &str {
    fn js_whitespace(c: char) -> bool {
        matches!(
            c,
            '\u{0009}'..='\u{000D}'
                | '\u{0020}'
                | '\u{00A0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
        )
    }
    text.trim_matches(js_whitespace)
}

/// JS `Number(savedSelection)` for the saved-selection leg: blank is
/// 0, decimal floats (`"3.0"`, `"1e2"`), exact-case `Infinity` with
/// an optional sign, and unsigned `0x`/`0b`/`0o` radix forms parse;
/// anything else is `NaN` (which never equals a row selection).
pub fn saved_selection_number(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = trimmed.strip_prefix(prefix) {
            if digits.is_empty() {
                return f64::NAN;
            }
            let mut value = 0.0f64;
            for digit in digits.chars() {
                let Some(digit) = digit.to_digit(radix) else {
                    return f64::NAN;
                };
                value = value * radix as f64 + digit as f64;
            }
            return value;
        }
    }
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if unsigned == "Infinity" {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if unsigned.eq_ignore_ascii_case("inf") || unsigned.eq_ignore_ascii_case("infinity") {
        return f64::NAN;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/// Progression catalog over an arena catalog (the construction shared
/// by `readArenaSelection` and the live prepare leg in
/// `application.ts`): regular levels, total with specials, and the
/// training/final arena numbers by case-insensitive `special`.
pub fn progression_catalog(catalog: &BaseArenaCatalog) -> ArenaProgressionCatalog {
    let special = |name: &str| {
        catalog
            .arenas
            .iter()
            .find(|arena| arena.special.to_lowercase() == name)
            .map(|arena| arena.number)
    };
    ArenaProgressionCatalog {
        regular_levels: catalog.regular_count,
        training: special("training"),
        final_level: special("final"),
        total_levels: catalog.regular_count
            + catalog
                .arenas
                .iter()
                .filter(|arena| !arena.special.is_empty())
                .count() as i64,
    }
}

/// Selection over restored archive entries (`readArenaSelection`
/// core): a fresh `q3` registry under the `arena-selection` identity,
/// progression cvars plus `ui_spSelection`, archive entries applied
/// only where the cvar is registered, then [`arena_selection`] over
/// the restored `ui_spSelection`. Opening/closing the configuration
/// content and reading the catalog stay with their owners.
pub fn arena_selection_from_entries(
    catalog: &BaseArenaCatalog,
    entries: &[CvarArchiveEntry],
) -> Result<ArenaSelection, String> {
    let owner = create_identity_owner("arena-selection");
    let mut cvars = CvarRegistry::new(
        CommandDialect::Q3,
        CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::ServerConsole,
            producer: None,
        },
    );
    let progress = BaseArenaProgression::new(&mut cvars, progression_catalog(catalog))?;
    progress
        .cvars
        .register(UI_SP_SELECTION_CVAR, "", CvarFlag::Archive.as_u32());
    let known: Vec<CvarArchiveEntry> = entries
        .iter()
        .filter(|entry| progress.cvars.find(&entry.name).is_some())
        .cloned()
        .collect();
    for entry in &known {
        progress
            .cvars
            .set_command_flags(&entry.name, &entry.value, "archive");
    }
    let saved = progress.cvars.variable_string(UI_SP_SELECTION_CVAR);
    Ok(arena_selection(catalog, &progress, &saved))
}

/// Read the launch-profile selection (`readArenaSelection`): catalog
/// progression restored from the `["source", content, provider]`
/// cvar archive under `q3`, without starting a world or writing
/// settings. The host opens the configuration content and reads the
/// catalog (`openInitialConfigurationContent` /
/// `readBaseArenaCatalog`), and closes the content afterwards.
pub fn read_arena_selection(
    catalog: &BaseArenaCatalog,
    store: &ConfigStore,
    source_content: &str,
    source_provider: &str,
) -> Result<ArenaSelection, String> {
    let owner = CvarArchiveOwner::new("source", &[source_content, source_provider]);
    let entries = load_cvar_archive(store, &owner, "q3");
    arena_selection_from_entries(catalog, &entries)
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
    /// Arena pick (`service.choose(map)` in the select menu): the
    /// owner records the map and opens its difficulty menu.
    Choose {
        map: String,
    },
    Play {
        map: String,
        skill: i64,
    },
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

impl ArenaListRow {
    /// Row image (`image: null` on every arena row).
    pub fn image(&self) -> Option<&str> {
        None
    }

    /// Row enabled flag (`enabled: true` on every arena row).
    pub fn enabled(&self) -> bool {
        true
    }
}

/// Control kind (`button` / `list` / `choice` in `UiControl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArenaControlKind {
    Button,
    List,
    Choice,
}

impl ArenaControlKind {
    /// TS `kind` spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            ArenaControlKind::Button => "button",
            ArenaControlKind::List => "list",
            ArenaControlKind::Choice => "choice",
        }
    }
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

impl ArenaControl {
    /// TS `kind`: list controls carry a row height, the tier control
    /// is the choice, everything else is a button.
    pub fn kind(&self) -> ArenaControlKind {
        if self.row_height.is_some() {
            ArenaControlKind::List
        } else if self.id.ends_with(":tier") {
            ArenaControlKind::Choice
        } else {
            ArenaControlKind::Button
        }
    }

    /// TS `visible` (`visible: true` on every arena control).
    pub fn visible(&self) -> bool {
        true
    }
}

/// One menu definition (`{ id, title, fullScreen, controls }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaMenuDef {
    pub id: String,
    pub title: String,
    pub controls: Vec<ArenaControl>,
}

impl ArenaMenuDef {
    /// TS `fullScreen` (`fullScreen: true` on every arena menu).
    pub fn full_screen(&self) -> bool {
        true
    }

    /// Find one control by id.
    pub fn control(&self, id: &str) -> Option<&ArenaControl> {
        self.controls.iter().find(|control| control.id == id)
    }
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
    /// With no selection TS keeps `tier` but recomputes `selected`
    /// over the empty row list, clearing it.
    pub fn normalize(&mut self, selection: Option<&ArenaSelection>) {
        let Some(selection) = selection else {
            self.selected = None;
            return;
        };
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
        let known = rows
            .iter()
            .any(|row| self.selected.as_deref() == Some(row.arena.map.as_str()));
        if !known {
            self.selected = rows
                .iter()
                .find(|row| Some(row.arena.map.clone()) == selection.current)
                .map(|row| row.arena.map.clone())
                .or_else(|| rows.first().map(|row| row.arena.map.clone()));
        }
    }

    /// Current row over the filtered tier rows (`rows.find(map ===
    /// selected)` in TS, where `rows` is tier-filtered).
    pub fn current_row<'a>(&self, selection: &'a ArenaSelection) -> Option<&'a ArenaSelectionRow> {
        let selected = self.selected.as_deref().unwrap_or_default();
        self.filtered_rows(selection)
            .into_iter()
            .find(|row| row.arena.map == selected)
    }

    pub fn filtered_rows<'a>(&self, selection: &'a ArenaSelection) -> Vec<&'a ArenaSelectionRow> {
        selection
            .rows
            .iter()
            .filter(|row| row.tier == self.tier)
            .collect()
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

    /// Play-button pick (`choose` in TS): the current row when
    /// available.
    pub fn choose(&self, selection: &ArenaSelection) -> Option<String> {
        self.pick(selection)
    }

    /// List activation (`activate` on the arenas list): the named
    /// filtered row when available, regardless of `selected`.
    pub fn activate_row(&self, selection: &ArenaSelection, value: &str) -> Option<String> {
        self.filtered_rows(selection)
            .into_iter()
            .find(|row| row.arena.map == value)
            .filter(|row| row.available)
            .map(|row| row.arena.map.clone())
    }

    pub fn opponents_label(current: Option<&ArenaSelectionRow>) -> String {
        match current {
            None => "No single-player arenas are available.".to_string(),
            Some(row) => {
                let bots = row.arena.bots.join(", ");
                let times = if bots.is_empty() {
                    "None"
                } else {
                    bots.as_str()
                };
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
    crate::scores::ARENA_DIFFICULTIES.to_vec()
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

    /// Root menu id (`BaseArenaMenus.root`).
    pub fn root(&self) -> &'static str {
        ARENA_PROGRESS_MENU
    }

    /// Map recorded by the last arena pick (`selectedMap` in TS).
    pub fn selected_map(&self) -> Option<&str> {
        self.selected_map.as_deref()
    }

    /// Menu-open hook: the selection menu resets `tier`/`selected`;
    /// every other arena menu's `open` is a no-op in TS.
    pub fn open_menu(&mut self, id: &str) {
        if id == ARENA_SELECTION_MENU {
            self.select_state.reset();
        }
    }

    /// Menu-close hook: a no-op on every arena menu in TS.
    pub fn close_menu(&mut self, _id: &str) {}

    /// Arena pick (`service.choose(map)` then open the difficulty menu).
    pub fn choose_arena(&mut self, map: &str) -> ArenaCommand {
        self.selected_map = Some(map.to_string());
        ArenaCommand::OpenMenu(ARENA_SKILL_MENU.to_string())
    }

    /// Tier choice callback (`select` on the tier control).
    pub fn select_arena_tier(&mut self, value: &str) {
        self.select_state.select_tier(value);
    }

    /// Arena row callback (`select` on the arenas list).
    pub fn select_arena_row(&mut self, value: &str) {
        self.select_state.select_row(value);
    }

    /// Play-button pick (`choose` in TS): records the current
    /// available arena and opens the difficulty menu.
    pub fn choose_current_arena(&mut self) -> Option<ArenaCommand> {
        let selection = self.service.selection()?;
        self.select_state.normalize(Some(&selection));
        let map = self.select_state.choose(&selection)?;
        Some(self.choose_arena(&map))
    }

    /// List activation (`activate` on the arenas list): records the
    /// named available arena and opens the difficulty menu.
    pub fn activate_arena_row(&mut self, value: &str) -> Option<ArenaCommand> {
        let selection = self.service.selection()?;
        self.select_state.normalize(Some(&selection));
        let map = self.select_state.activate_row(&selection, value)?;
        Some(self.choose_arena(&map))
    }

    /// Result diff (`update` in TS): `JSON.stringify([result, podium])`.
    pub fn update(&mut self) -> Vec<ArenaCommand> {
        let Some(result) = self.service.result() else {
            self.shown = None;
            return Vec::new();
        };
        let identity = format!(
            "rank={} next={} podium={:?}",
            result.rank, result.next_level, result.podium
        );
        if self.shown.as_deref() == Some(identity.as_str()) {
            return Vec::new();
        }
        self.shown = Some(identity);
        vec![
            ArenaCommand::CloseAll,
            ArenaCommand::OpenMenu(ARENA_RESULT_MENU.to_string()),
        ]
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
            ArenaAction::Choose { map } => Some(self.choose_arena(map)),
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
                Some(map) => ArenaAction::Play {
                    map: map.clone(),
                    skill,
                },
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
        controls.push(button(
            "skill-back",
            "Back",
            420.0,
            ArenaAction::CloseMenu,
            true,
        ));
        ArenaMenuDef {
            id: ARENA_SKILL_MENU.to_string(),
            title: "Difficulty".to_string(),
            controls,
        }
    }

    /// Progress menu (`menu:application:arena-progress`).
    pub fn progress_menu(&self) -> ArenaMenuDef {
        let rows = self
            .service
            .progress()
            .into_iter()
            .enumerate()
            .map(|(index, (label, value))| ArenaListRow {
                id: index.to_string(),
                cells: vec![label, value],
            })
            .collect::<Vec<_>>();
        let mut controls = vec![ArenaControl {
            id: "ui:arena:progress".to_string(),
            label: "Progress and awards".to_string(),
            rect: Rect {
                x: 48.0,
                y: 96.0,
                width: 544.0,
                height: 231.0,
            },
            row_height: Some(33.0),
            rows,
            selected: None,
            choices: Vec::new(),
            enabled: true,
            action: None,
        }];
        controls.push(button(
            "select",
            "Choose an arena",
            336.0,
            ArenaAction::OpenMenu(ARENA_SELECTION_MENU.to_string()),
            true,
        ));
        controls.push(button(
            "reset",
            "Reset progress...",
            376.0,
            ArenaAction::OpenMenu(ARENA_RESET_MENU.to_string()),
            true,
        ));
        controls.push(button("back", "Back", 424.0, ArenaAction::CloseMenu, true));
        ArenaMenuDef {
            id: ARENA_PROGRESS_MENU.to_string(),
            title: "Arena progress".to_string(),
            controls,
        }
    }

    /// Reset-confirm menu.
    pub fn reset_menu(&self) -> ArenaMenuDef {
        ArenaMenuDef {
            id: ARENA_RESET_MENU.to_string(),
            title: "Reset arena progress and awards?".to_string(),
            controls: vec![
                button(
                    "cancel",
                    "Keep progress",
                    180.0,
                    ArenaAction::CloseMenu,
                    true,
                ),
                button(
                    "confirm-reset",
                    "Reset progress",
                    230.0,
                    ArenaAction::Reset,
                    true,
                ),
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
                let label = format!(
                    "{}. {}\u{20}\u{20}\u{20}{}",
                    player.rank,
                    self.service.player_name(player.client as i64),
                    player.score
                );
                controls.push(button(
                    &format!("podium:{index}"),
                    &label,
                    96.0 + index as f64 * 38.0,
                    ArenaAction::NoOp,
                    false,
                ));
            }
        }
        let next_enabled = result.as_ref().is_some_and(|result| result.next_level >= 0);
        controls.push(button("retry", "Retry", 258.0, ArenaAction::Retry, true));
        controls.push(button(
            "next",
            "Next match",
            300.0,
            ArenaAction::Next,
            next_enabled,
        ));
        controls.push(button(
            "arenas",
            "Choose an arena",
            342.0,
            ArenaAction::OpenMenu(ARENA_SELECTION_MENU.to_string()),
            true,
        ));
        controls.push(button(
            "awards",
            "Progress and awards",
            384.0,
            ArenaAction::OpenMenu(ARENA_PROGRESS_MENU.to_string()),
            true,
        ));
        controls.push(button("main", "Main menu", 426.0, ArenaAction::Quit, true));
        ArenaMenuDef {
            id: ARENA_RESULT_MENU.to_string(),
            title,
            controls,
        }
    }

    /// Selection menu definition (normalizes tier/selection like TS).
    pub fn selection_menu(&mut self) -> ArenaMenuDef {
        let selection = self.service.selection();
        selection_menu_def(
            ARENA_SELECTION_MENU,
            &mut self.select_state,
            selection.as_ref(),
        )
    }
}

/// Selection menu over an explicit snapshot
/// (`registerArenaSelectionMenu` render leg, shared by
/// [`ArenaMenus`] and [`ArenaSelectMenu`]). Normalizes
/// tier/selection in `state` like TS, including the null-selection
/// leg (tier kept, selected cleared, tier control disabled).
pub fn selection_menu_def(
    id: &str,
    state: &mut ArenaSelectState,
    selection: Option<&ArenaSelection>,
) -> ArenaMenuDef {
    let selection = selection.cloned();
    state.normalize(selection.as_ref());
    let select_state = state;
    let filtered: Vec<(String, String, bool, String)> = match &selection {
        Some(selection) => select_state
            .filtered_rows(selection)
            .into_iter()
            .map(|row| {
                (
                    row.arena.map.clone(),
                    row.arena.title.clone(),
                    row.available,
                    row.record.clone(),
                )
            })
            .collect(),
        None => Vec::new(),
    };
    let current = selection
        .as_ref()
        .and_then(|selection| select_state.current_row(selection));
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
        selected: Some(select_state.tier.clone()),
        choices: selection
            .as_ref()
            .map(|selection| selection.tiers.clone())
            .unwrap_or_default(),
        enabled: selection.is_some(),
        action: None,
    });
    controls.push(ArenaControl {
        id: crate::scores::arena_control_id("arenas"),
        label: "Arenas".to_string(),
        rect: Rect {
            x: 48.0,
            y: 124.0,
            width: 544.0,
            height: 156.0,
        },
        row_height: Some(39.0),
        rows: filtered
            .iter()
            .map(|(map, title, available, record)| ArenaListRow {
                id: map.clone(),
                cells: vec![
                    title.clone(),
                    if *available {
                        record.clone()
                    } else {
                        "Locked".to_string()
                    },
                ],
            })
            .collect(),
        selected: select_state.selected.clone(),
        choices: Vec::new(),
        enabled: !filtered.is_empty(),
        action: None,
    });
    controls.push(select_label(
        "opponents",
        &ArenaSelectState::opponents_label(current_owned.as_ref()),
        286.0,
    ));
    controls.push(select_label(
        "limits",
        &ArenaSelectState::limits_label(current_owned.as_ref()),
        318.0,
    ));
    let play_enabled = current_owned.as_ref().is_some_and(|row| row.available);
    controls.push(ArenaControl {
        id: crate::scores::arena_control_id("play"),
        label: ArenaSelectState::play_label(current_owned.as_ref()),
        rect: Rect {
            x: 48.0,
            y: 352.0,
            width: 544.0,
            height: 30.0,
        },
        row_height: None,
        rows: Vec::new(),
        selected: None,
        choices: Vec::new(),
        enabled: play_enabled,
        action: Some(match &current_owned {
            Some(row) if row.available => ArenaAction::Choose {
                map: row.arena.map.clone(),
            },
            _ => ArenaAction::NoOp,
        }),
    });
    controls.push(ArenaControl {
        id: crate::scores::arena_control_id("back"),
        label: "Back".to_string(),
        rect: Rect {
            x: 48.0,
            y: 390.0,
            width: 544.0,
            height: 30.0,
        },
        row_height: None,
        rows: Vec::new(),
        selected: None,
        choices: Vec::new(),
        enabled: true,
        action: Some(ArenaAction::CloseMenu),
    });
    ArenaMenuDef {
        id: id.to_string(),
        title: "Choose an arena".to_string(),
        controls,
    }
}

/// Standalone selection menu (`registerArenaSelectionMenu`): one
/// menu id bound to a read/choose service, as registered for
/// `menu:application:arena-selection` by `BaseArenaMenus` and for
/// `menu:library:arena-selection` by `StartupMenu`. The returned
/// disposer in TS is the owner drop here.
pub struct ArenaSelectMenu<S> {
    id: String,
    service: S,
    state: ArenaSelectState,
}

impl<S: ArenaSelectService> ArenaSelectMenu<S> {
    pub fn new(id: &str, service: S) -> Self {
        Self {
            id: id.to_string(),
            service,
            state: ArenaSelectState::new(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn service(&self) -> &S {
        &self.service
    }

    pub fn service_mut(&mut self) -> &mut S {
        &mut self.service
    }

    pub fn state(&self) -> &ArenaSelectState {
        &self.state
    }

    /// Menu-open hook (`open`: `tier = ""; selected = null`).
    pub fn open(&mut self) {
        self.state.reset();
    }

    /// Menu-close hook: a no-op in TS.
    pub fn close(&mut self) {}

    /// Menu definition over `service.read()`.
    pub fn menu(&mut self) -> ArenaMenuDef {
        let selection = self.service.read();
        selection_menu_def(&self.id.clone(), &mut self.state, selection.as_ref())
    }

    /// Tier choice callback (`select` on the tier control).
    pub fn select_tier(&mut self, value: &str) {
        self.state.select_tier(value);
    }

    /// Arena row callback (`select` on the arenas list).
    pub fn select_row(&mut self, value: &str) {
        self.state.select_row(value);
    }

    /// Play-button pick (`choose` in TS): picks the current
    /// available arena through `service.choose`.
    pub fn choose(&mut self) -> bool {
        let Some(selection) = self.service.read() else {
            return false;
        };
        self.state.normalize(Some(&selection));
        match self.state.choose(&selection) {
            Some(map) => {
                self.service.choose(&map);
                true
            }
            None => false,
        }
    }

    /// List activation (`activate` on the arenas list): picks the
    /// named available arena through `service.choose`.
    pub fn activate_row(&mut self, value: &str) -> bool {
        let Some(selection) = self.service.read() else {
            return false;
        };
        self.state.normalize(Some(&selection));
        match self.state.activate_row(&selection, value) {
            Some(map) => {
                self.service.choose(&map);
                true
            }
            None => false,
        }
    }

    /// Execute one control action: `Choose` picks through the
    /// service (which opens the owner's difficulty menu), `Back`
    /// closes; other actions do not occur on this menu.
    pub fn dispatch(&mut self, action: &ArenaAction) -> Option<ArenaCommand> {
        match action {
            ArenaAction::Choose { map } => {
                self.service.choose(map);
                None
            }
            ArenaAction::CloseMenu => Some(ArenaCommand::CloseMenu),
            _ => None,
        }
    }
}

/// Label whitespace: TS uses three spaces between rank/name/score.
pub fn podium_label(rank: i64, name: &str, score: i64) -> String {
    format!("{rank}. {name}   {score}")
}

// ---------------------------------------------------------------------------
// Full postgame presentation (`ArenaPostgamePresentation` result +
// podium): the value `BaseArenaMenus.update` diffs by
// `JSON.stringify([result.result, result.podium])` and the live
// `result()` in `application.ts` polls for announcements/movies.
// ---------------------------------------------------------------------------

/// Winner announcement delay (`winnerAnnouncementAfterMilliseconds`).
pub const WINNER_ANNOUNCEMENT_AFTER_MS: f64 = 1000.0;

/// Full result-menu snapshot: progression result plus podium.
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaPostgameMenuView {
    pub result: ArenaProgressionResult,
    pub podium: Vec<ArenaPodiumPlayer>,
}

impl ArenaPostgameMenuView {
    /// Menu snapshot subset the result menu renders.
    pub fn menu_result(&self) -> ArenaMenuResult {
        ArenaMenuResult {
            rank: self.result.rank,
            next_level: self.result.next_level,
            podium: self.podium.clone(),
        }
    }

    /// `JSON.stringify([result.result, result.podium])` with TS key
    /// order (`rank, completedTier, unlockedMovie, awards,
    /// nextLevel` / `client, rank, score`).
    pub fn identity(&self) -> String {
        result_identity(self)
    }
}

/// `JSON.stringify([result.result, result.podium])` equivalent.
pub fn result_identity(view: &ArenaPostgameMenuView) -> String {
    let awards = view
        .result
        .awards
        .iter()
        .map(|award| format!("{{\"medal\":{},\"amount\":{}}}", award.medal, award.amount))
        .collect::<Vec<_>>()
        .join(",");
    let movie = match view.result.unlocked_movie {
        Some(movie) => movie.to_string(),
        None => "null".to_string(),
    };
    let podium = view
        .podium
        .iter()
        .map(|player| {
            format!(
                "{{\"client\":{},\"rank\":{},\"score\":{}}}",
                player.client, player.rank, player.score
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "[{{\"rank\":{},\"completedTier\":{},\"unlockedMovie\":{},\"awards\":[{}],\"nextLevel\":{}}},[{}]]",
        view.result.rank, view.result.completed_tier, movie, awards, view.result.next_level, podium
    )
}

/// Result-identity diff (`BaseArenaMenus.update` over the full
/// presentation): a new identity closes all menus and opens the
/// result menu; no result clears the shown identity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArenaResultTracker {
    shown: Option<String>,
}

impl ArenaResultTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, view: Option<&ArenaPostgameMenuView>) -> Vec<ArenaCommand> {
        let Some(view) = view else {
            self.shown = None;
            return Vec::new();
        };
        let identity = view.identity();
        if self.shown.as_deref() == Some(identity.as_str()) {
            return Vec::new();
        }
        self.shown = Some(identity);
        vec![
            ArenaCommand::CloseAll,
            ArenaCommand::OpenMenu(ARENA_RESULT_MENU.to_string()),
        ]
    }
}

// ---------------------------------------------------------------------------
// Live service factory (`baseArenaMenu` in `application.ts`): skill
// clamp, play/retry/next/quit/reset plans, progress rows, player
// names, and the timed winner/movie polling inside `result()`.
// Side effects are reported as plans for the host to execute
// (cvar write, queued seat command, quit request, admitted source
// command); the seat stays with the host.
// ---------------------------------------------------------------------------

/// Side effect for the host (`cvars.set` / `queueCommand` /
/// `requestQuit` / `requestedCommands.admit` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum ArenaLiveCommand {
    SetCvar {
        name: String,
        value: String,
        force: bool,
    },
    QueueCommand {
        name: String,
        args: Vec<String>,
    },
    RequestQuit,
    AdmitSourceCommand {
        name: String,
        args: Vec<String>,
    },
}

/// Skill clamp (`value >= 5 ? 5 : ... : 1` in TS).
pub fn clamp_arena_skill(value: f64) -> i64 {
    if value >= 5.0 {
        5
    } else if value >= 4.0 {
        4
    } else if value >= 3.0 {
        3
    } else if value >= 2.0 {
        2
    } else {
        1
    }
}

/// Current skill (`q3Source()?.host.cvars.variableValue("g_spSkill")
/// ?? 2`, clamped): `None` when there is no Q3 source.
pub fn arena_skill(value: Option<f64>) -> i64 {
    clamp_arena_skill(value.unwrap_or(2.0))
}

/// Progress rows (`progress` in TS): every catalog arena by title
/// (`Available`/`Locked`, or `Best rank {rank}, skill {skill}`),
/// then the six medal counts. Matches the
/// [`BaseArenaMenuService::progress`] row shape.
pub fn arena_progress_rows(
    catalog: &BaseArenaCatalog,
    progress: &BaseArenaProgression,
) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = catalog
        .arenas
        .iter()
        .map(|arena| {
            let (rank, skill) = progress.best(arena.number);
            let value = if rank == 0 {
                if progress.level_available(arena.number) {
                    "Available".to_string()
                } else {
                    "Locked".to_string()
                }
            } else {
                format!("Best rank {rank}, skill {skill}")
            };
            (arena.title.clone(), value)
        })
        .collect();
    for (medal, label) in ARENA_MEDAL_LABELS.iter().enumerate() {
        rows.push((label.to_string(), progress.award(medal as i64).to_string()));
    }
    rows
}

/// Play plan (`play` in TS): the arena must exist by exact map and
/// be unlocked, and the Q3 source owner must be present; then set
/// `g_spSkill` (forced) and queue `spmap`.
pub fn play_plan(
    catalog: &BaseArenaCatalog,
    progress: &BaseArenaProgression,
    map: &str,
    skill: i64,
    has_owner: bool,
) -> Result<Vec<ArenaLiveCommand>, String> {
    let row = catalog.arenas.iter().find(|arena| arena.map == map);
    if row.is_none_or(|arena| !progress.level_available(arena.number)) {
        return Err("That arena is not unlocked in this profile.".to_string());
    }
    if !has_owner {
        return Err("Arena selection lost its game owner".to_string());
    }
    Ok(vec![
        ArenaLiveCommand::SetCvar {
            name: G_SP_SKILL_CVAR.to_string(),
            value: skill.to_string(),
            force: true,
        },
        ArenaLiveCommand::QueueCommand {
            name: "spmap".to_string(),
            args: vec![map.to_string()],
        },
    ])
}

/// Retry plan (`retry` in TS): `spmap` the current map again.
pub fn retry_plan(map: &str) -> Vec<ArenaLiveCommand> {
    vec![ArenaLiveCommand::QueueCommand {
        name: "spmap".to_string(),
        args: vec![map.to_string()],
    }]
}

/// Next plan (`next` in TS): `spmap` the arena at the progression
/// current level, when one exists.
pub fn next_plan(
    catalog: &BaseArenaCatalog,
    progress: &BaseArenaProgression,
) -> Vec<ArenaLiveCommand> {
    match catalog
        .arenas
        .iter()
        .find(|arena| arena.number == progress.current_level())
    {
        Some(next) => vec![ArenaLiveCommand::QueueCommand {
            name: "spmap".to_string(),
            args: vec![next.map.clone()],
        }],
        None => Vec::new(),
    }
}

/// Quit plan (`quit` in TS: `requestQuit`).
pub fn quit_plan() -> Vec<ArenaLiveCommand> {
    vec![ArenaLiveCommand::RequestQuit]
}

/// Reset plan (`reset` in TS): admit the `arena-reset` source
/// command with no arguments.
pub fn reset_plan() -> Vec<ArenaLiveCommand> {
    vec![ArenaLiveCommand::AdmitSourceCommand {
        name: "arena-reset".to_string(),
        args: Vec::new(),
    }]
}

/// Player display name (`playerName` in TS): the client netname
/// when a Q3 source resolves it, else `Player {client + 1}`.
pub fn player_name_or_fallback(name: Option<&str>, client: i64) -> String {
    match name {
        Some(name) => name.to_string(),
        None => format!("Player {}", client + 1),
    }
}

/// Winner announcement name: netname with `/\^[0-9]/g` color codes
/// stripped, lowercased.
pub fn winner_announcement_name(netname: &str) -> String {
    let chars: Vec<char> = netname.chars().collect();
    let mut stripped = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '^'
            && chars
                .get(index + 1)
                .is_some_and(|next| next.is_ascii_digit())
        {
            index += 2;
        } else {
            stripped.push(chars[index]);
            index += 1;
        }
    }
    stripped.to_lowercase()
}

/// Postgame music plan (`completeBaseArena` in TS): the
/// presentation `musicCommand` split on spaces, queued as `music`
/// with the remaining words.
pub fn postgame_music_plan(music_command: &str) -> Vec<ArenaLiveCommand> {
    vec![ArenaLiveCommand::QueueCommand {
        name: "music".to_string(),
        args: music_command
            .split(' ')
            .skip(1)
            .map(str::to_string)
            .collect(),
    }]
}

/// Timed result polling state (`announced` / `moviePlayed` beside
/// `resultAt` in `application.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArenaResultAnnouncer {
    announced: bool,
    movie_played: bool,
}

impl ArenaResultAnnouncer {
    pub fn new() -> Self {
        Self::default()
    }

    /// New recorded result (`announced = moviePlayed = false`).
    pub fn reset_for_result(&mut self) {
        self.announced = false;
        self.movie_played = false;
    }

    /// Duplicate-round result (`announced = moviePlayed = true`, so
    /// neither the announcement nor the movie replays).
    pub fn mark_duplicate(&mut self) {
        self.announced = true;
        self.movie_played = true;
    }

    pub fn announced(&self) -> bool {
        self.announced
    }

    pub fn movie_played(&self) -> bool {
        self.movie_played
    }

    /// One `result()` poll at `elapsed_ms` past the result:
    /// announce the winner once after
    /// [`WINNER_ANNOUNCEMENT_AFTER_MS`] (`youwin` on rank 1, else
    /// `{name}_wins` for the podium winner's sanitized netname,
    /// skipped when the name is empty), and play the unlocked tier
    /// movie once after `5000 + max(5000, awards * 2000)` ms
    /// (`end.RoQ` when the final tier completed, else
    /// `tier{movie}.RoQ`). `winner_netname` is the host-resolved
    /// netname of `podium[0]` (`None` for an empty podium or a
    /// missing Q3 source, both `""` in TS).
    pub fn poll(
        &mut self,
        view: &ArenaPostgameMenuView,
        elapsed_ms: f64,
        winner_netname: Option<&str>,
        progression: &ArenaProgressionCatalog,
    ) -> Vec<ArenaLiveCommand> {
        let mut commands = Vec::new();
        if !self.announced && elapsed_ms >= WINNER_ANNOUNCEMENT_AFTER_MS {
            self.announced = true;
            let name = match (view.podium.first(), winner_netname) {
                (Some(_), Some(netname)) => winner_announcement_name(netname),
                _ => String::new(),
            };
            if view.result.rank == 1 || !name.is_empty() {
                let sound = if view.result.rank == 1 {
                    "sound/player/announce/youwin.wav".to_string()
                } else {
                    format!("sound/player/announce/{name}_wins.wav")
                };
                commands.push(ArenaLiveCommand::QueueCommand {
                    name: "play".to_string(),
                    args: vec![sound],
                });
            }
        }
        if !self.movie_played {
            if let Some(movie) = view.result.unlocked_movie {
                let delay = 5000.0 + (5000.0f64).max(view.result.awards.len() as f64 * 2000.0);
                if elapsed_ms >= delay {
                    self.movie_played = true;
                    let file = if progression.final_level.is_some()
                        && view.result.completed_tier == progression.regular_levels / 4 + 1
                    {
                        "end.RoQ".to_string()
                    } else {
                        format!("tier{movie}.RoQ")
                    };
                    commands.push(ArenaLiveCommand::QueueCommand {
                        name: "cinematic".to_string(),
                        args: vec![file],
                    });
                }
            }
        }
        commands
    }
}
