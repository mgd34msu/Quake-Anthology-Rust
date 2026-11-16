// NEEDS-LIB-REGISTRATION: pub mod app_startup_menu_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup menu live layer.
//! Port of `src/app/bootstrap/startup-menu.ts` (`StartupMenu`,
//! `StartupMenuOptions`, menu registration, `draw` titles,
//! `ensureActiveMenu`, `setStatus`/`isBusy`, input guards) and
//! the catalog-loading half of
//! `src/app/bootstrap/startup-selection.ts` (`StartupSelectionModel`
//! catalog projection: `productChoice`, `presets`,
//! `resolvePreset` map/model/skill validation, monster helpers,
//! `createStartupSelection` choice tables).
//!
//! The selection draft itself stays in
//! [`crate::app_ui_frontend`] (`FrontendDraft`); the menu
//! controller, save listing, and library services stay
//! host-bound (`NativeUiController`, `app_startup_saves`,
//! `app_startup_library`). This module owns the registration
//! table (which menu binds which service), the native-preset
//! generation, and the pure menu facts (titles, pages, scroll,
//! hosting drafts) over the host-supplied catalog views.

use quake_contracts::content::GameFamily;

use crate::app_ui_frontend::{
    discover_map_choices_live, discover_model_choices_live, discover_skin_choices_live,
    SelectionChoice, STARTUP_BROWSER_DETAILS_MENU, STARTUP_BROWSER_FILTERS_MENU,
    STARTUP_BROWSER_MENU, STARTUP_HOSTING_MENU, STARTUP_LIBRARY_MENU, STARTUP_LOAD_MENU,
    STARTUP_MAIN_MENU, STARTUP_NATIVE_CAMPAIGN_MENU, STARTUP_NATIVE_DIFFICULTY_MENU,
    STARTUP_NATIVE_FAMILY_MENU, STARTUP_OPTIONS_MENU, STARTUP_ROSTER_MENU, STARTUP_SELECT_MENU,
    STARTUP_SESSION_MENU, STARTUP_SOUND_MENU,
};

// ---------------------------------------------------------------------------
// Menu registration (constructor `register(...)` calls in
// `startup-menu.ts`): every startup menu and the service owner
// the controller binds. The controller itself stays host-bound;
// this table is the registration contract.
// ---------------------------------------------------------------------------

/// Service owner behind a startup menu (TS constructor bindings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOwner {
    /// `StartupMenu` itself (main, native family/campaign/
    /// difficulty, session builder, hosting, options hub).
    StartupMenu,
    /// `registerLibraryMenu` pages (`app_startup_library`).
    Library,
    /// `registerArenaSelectionMenu`.
    ArenaSelection,
    /// `registerLocalLobbyMenu`.
    LocalLobby,
    /// `registerModMenu`.
    ModMenu,
    /// `registerSettingsMenus` / binding / gyro / LLM pages.
    Settings,
    /// `StartupServerBrowser` pages (`app_server_browser_live`).
    ServerBrowser,
    /// `StartupSelectionModel` rows (select / roster pages).
    Selection,
    /// `StartupSaves` (`app_startup_saves`).
    Saves,
}

/// One startup-menu registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRegistration {
    pub id: &'static str,
    pub owner: MenuOwner,
}

/// Startup display settings menu (`menu:settings:display:0`).
pub const STARTUP_DISPLAY_MENU: &str = "menu:settings:display:0";
/// Startup controls settings menu (`menu:settings:input:0`).
pub const STARTUP_CONTROLS_MENU: &str = "menu:settings:input:0";
/// Startup accessibility settings menu.
pub const STARTUP_ACCESSIBILITY_MENU: &str = "menu:settings:accessibility:0";

/// Every startup menu the `StartupMenu` constructor registers.
pub fn registered_menus() -> Vec<MenuRegistration> {
    vec![
        MenuRegistration { id: STARTUP_MAIN_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_LIBRARY_MENU, owner: MenuOwner::Library },
        MenuRegistration { id: STARTUP_NATIVE_FAMILY_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_NATIVE_CAMPAIGN_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_NATIVE_DIFFICULTY_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_SESSION_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_HOSTING_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_OPTIONS_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_DISPLAY_MENU, owner: MenuOwner::Settings },
        MenuRegistration { id: STARTUP_SOUND_MENU, owner: MenuOwner::StartupMenu },
        MenuRegistration { id: STARTUP_CONTROLS_MENU, owner: MenuOwner::Settings },
        MenuRegistration { id: STARTUP_ACCESSIBILITY_MENU, owner: MenuOwner::Settings },
        MenuRegistration { id: STARTUP_BROWSER_MENU, owner: MenuOwner::ServerBrowser },
        MenuRegistration { id: STARTUP_BROWSER_FILTERS_MENU, owner: MenuOwner::ServerBrowser },
        MenuRegistration { id: STARTUP_BROWSER_DETAILS_MENU, owner: MenuOwner::ServerBrowser },
        MenuRegistration { id: STARTUP_SELECT_MENU, owner: MenuOwner::Selection },
        MenuRegistration { id: STARTUP_ROSTER_MENU, owner: MenuOwner::Selection },
        MenuRegistration { id: STARTUP_LOAD_MENU, owner: MenuOwner::Saves },
    ]
}

/// `familyLabel` in `startup-menu.ts`.
pub fn family_label(family: &str) -> &'static str {
    match family {
        "q1" => "Quake",
        "q2" => "Quake II",
        _ => "Quake III Arena",
    }
}

/// `draw` title chain in `startup-menu.ts`: the active menu's
/// title (select pages show the row label or `Choose`).
pub fn draw_title(active: &str, select_label: Option<&str>, family: &str) -> String {
    if active == STARTUP_MAIN_MENU {
        "QUAKE".to_string()
    } else if active == STARTUP_SESSION_MENU {
        "Custom game".to_string()
    } else if active == STARTUP_HOSTING_MENU {
        "Host a game".to_string()
    } else if active == STARTUP_LIBRARY_MENU {
        "Library".to_string()
    } else if active == STARTUP_NATIVE_FAMILY_MENU {
        "Play a game".to_string()
    } else if active == STARTUP_NATIVE_CAMPAIGN_MENU {
        family_label(family).to_string()
    } else if active == STARTUP_NATIVE_DIFFICULTY_MENU {
        "Difficulty".to_string()
    } else if active == STARTUP_ROSTER_MENU {
        "Custom roster".to_string()
    } else if active == STARTUP_SELECT_MENU {
        select_label.unwrap_or("Choose").to_string()
    } else if active == STARTUP_BROWSER_MENU {
        "Find servers".to_string()
    } else if active == STARTUP_BROWSER_DETAILS_MENU {
        "Server details".to_string()
    } else if active == STARTUP_BROWSER_FILTERS_MENU {
        "Server filters".to_string()
    } else if active == STARTUP_OPTIONS_MENU {
        "Options".to_string()
    } else if active.ends_with(":display:0") {
        "Display".to_string()
    } else if active == STARTUP_SOUND_MENU {
        "Sound".to_string()
    } else if active.ends_with(":input:0") {
        "Controls".to_string()
    } else {
        "Load Game".to_string()
    }
}

/// `ensureActiveMenu` in `startup-menu.ts`: an active menu wins,
/// otherwise the main menu opens.
pub fn ensure_active_menu(active: Option<&str>) -> String {
    match active {
        Some(current) => current.to_string(),
        None => STARTUP_MAIN_MENU.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Catalog projection (`startup-selection.ts`: `unavailable` /
// `productChoice` / monster helpers): the host supplies the
// installed-catalog product table; this module owns the choice
// projection every select row validates against.
// ---------------------------------------------------------------------------

/// One installed-catalog product view
/// (`CatalogProduct` subset: expectation + availability).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogProduct {
    pub id: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub title: String,
    pub installed: bool,
    /// Unavailable reason (`Missing: ...` / resolver reason).
    pub unavailable: Option<String>,
    /// Authored campaign start-map witness (`mapWitness`).
    pub map_witness: Option<String>,
}

/// One catalog choice (`StartupSelectionChoice`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogChoice {
    pub id: String,
    pub label: String,
    pub unavailable: Option<String>,
    /// Picker group header (`Quake` / `Quake II` / `Quake III Arena`).
    pub group: Option<String>,
    /// Picker edition filter (`classic` / `rerelease`).
    pub edition: Option<String>,
}

impl CatalogChoice {
    /// Plain example choice (`choice` helper in TS).
    pub fn choice(id: &str, label: &str) -> Self {
        CatalogChoice {
            id: id.to_string(),
            label: label.to_string(),
            unavailable: None,
            group: None,
            edition: None,
        }
    }

    /// Draft choice for [`FrontendDraft`] (group/edition stay
    /// picker-side).
    pub fn draft(&self) -> SelectionChoice {
        match &self.unavailable {
            None => SelectionChoice::available(self.id.clone(), self.label.clone()),
            Some(reason) => SelectionChoice::unavailable(
                self.id.clone(),
                self.label.clone(),
                reason.clone(),
            ),
        }
    }
}

/// `productChoice` in `startup-selection.ts`.
pub fn product_choice(product: &CatalogProduct) -> CatalogChoice {
    let group = if product.family == "q1" {
        "Quake"
    } else if product.family == "q2" {
        "Quake II"
    } else {
        "Quake III Arena"
    };
    CatalogChoice {
        id: product.id.clone(),
        label: product.title.clone(),
        unavailable: product.unavailable.clone(),
        group: Some(group.to_string()),
        edition: match product.edition.as_str() {
            "classic" | "rerelease" => Some(product.edition.clone()),
            _ => None,
        },
    }
}

/// Q1 color names (`q1ColorNames` in `startup-selection.ts`).
pub const Q1_COLOR_NAMES: [&str; 14] = [
    "White", "Brown", "Slate", "Olive", "Red", "Ochre", "Rust", "Peach", "Mauve", "Rose", "Khaki",
    "Teal", "Yellow", "Blue",
];

/// Color choice row (`colorChoices` in `startup-selection.ts`).
pub fn color_choices() -> Vec<CatalogChoice> {
    Q1_COLOR_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| CatalogChoice::choice(&index.to_string(), name))
        .collect()
}

/// `monsterLabel` in `startup-selection.ts`.
pub fn monster_label(classname: &str) -> String {
    let known = match classname {
        "monster_army" => return "Grunt".to_string(),
        "monster_demon1" => return "Fiend".to_string(),
        "monster_wizard" => return "Scrag".to_string(),
        "monster_shalrath" => return "Vore".to_string(),
        "monster_tarbaby" => return "Spawn".to_string(),
        _ => classname,
    };
    let _ = known;
    classname
        .strip_prefix("monster_")
        .unwrap_or(classname)
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `monsterProgramSuffix` in `startup-selection.ts`.
pub fn monster_program_suffix(program: &str) -> String {
    if program == "id1" || program == "baseq2" {
        String::new()
    } else {
        format!(" {program}")
    }
}

/// `monsterSourceTitle` in `startup-selection.ts`.
pub fn monster_source_title(family: &str, program: &str, title: Option<&str>) -> String {
    if program == "id1" || program == "baseq2" {
        (if family == "q1" { "Quake" } else { "Quake II" }).to_string()
    } else {
        title.unwrap_or(program).to_string()
    }
}

// ---------------------------------------------------------------------------
// Native presets (`presets` in `startup-selection.ts`): campaign
// titles plus mode variants, unified per family (the edition
// toggle only picks the launch variant).
// ---------------------------------------------------------------------------

/// One native preset (`StartupNativePreset`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePreset {
    pub id: String,
    pub label: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub difficulties: Vec<CatalogChoice>,
    pub default_skill: String,
    pub unavailable: Option<String>,
    /// Product this variant launches (`productId`).
    pub product_id: Option<String>,
    /// Match rules for mode variants.
    pub rules: Option<String>,
    /// Mode for mode variants (singleplayer / coop / deathmatch).
    pub mode: Option<String>,
}

/// Campaign difficulties for a family (Q3 1-5, others 0-3).
pub fn preset_difficulties(family: &str) -> Vec<CatalogChoice> {
    if family == "q3" {
        vec![
            CatalogChoice::choice("1", "I Can Win"),
            CatalogChoice::choice("2", "Bring It On"),
            CatalogChoice::choice("3", "Hurt Me Plenty"),
            CatalogChoice::choice("4", "Hardcore"),
            CatalogChoice::choice("5", "Nightmare"),
        ]
    } else {
        vec![
            CatalogChoice::choice("0", "Easy"),
            CatalogChoice::choice("1", "Normal"),
            CatalogChoice::choice("2", "Hard"),
            CatalogChoice::choice("3", "Nightmare"),
        ]
    }
}

/// Campaign titles over the installed catalog
/// (`presets` campaign leg): installed, expected, classic or
/// rerelease, excluding the ctf/lmctf campaigns.
pub fn campaign_presets(products: &[CatalogProduct], expected_ids: &[&str]) -> Vec<NativePreset> {
    products
        .iter()
        .filter(|product| {
            product.installed
                && expected_ids.contains(&product.id.as_str())
                && (product.edition == "classic" || product.edition == "rerelease")
                && product.campaign != "ctf"
                && product.campaign != "lmctf"
        })
        .map(|product| {
            let difficulties = preset_difficulties(&product.family);
            NativePreset {
                label: product.title.clone(),
                default_skill: if product.family == "q3" {
                    "2".to_string()
                } else {
                    "1".to_string()
                },
                id: product.id.clone(),
                family: product.family.clone(),
                edition: product.edition.clone(),
                campaign: product.campaign.clone(),
                difficulties,
                unavailable: None,
                product_id: None,
                rules: None,
                mode: None,
            }
        })
        .collect()
}

/// Every supported mode as a first-class entry
/// (`presets` mode leg): q1 mg1/dopa horde, q3 horde + ctf,
/// every campaign tag, q2 deathball.
pub fn mode_presets(campaigns: &[NativePreset]) -> Vec<NativePreset> {
    let mut modes = Vec::new();
    for preset in campaigns {
        if preset.family == "q1" && (preset.campaign == "mg1" || preset.campaign == "dopa") {
            modes.push(mode_variant(preset, "horde", "Horde", "singleplayer"));
        }
        if preset.family == "q3" {
            modes.push(mode_variant(preset, "horde", "Horde", "singleplayer"));
            modes.push(mode_variant(preset, "ctf", "Capture the Flag", "deathmatch"));
        }
        modes.push(mode_variant(preset, "tag", "Tag", "deathmatch"));
        if preset.family == "q2" {
            modes.push(mode_variant(preset, "deathball", "DeathBall", "deathmatch"));
        }
    }
    modes
}

fn mode_variant(preset: &NativePreset, rules: &str, text: &str, mode: &str) -> NativePreset {
    NativePreset {
        id: format!("{}:{rules}", preset.id),
        label: format!("{} — {text}", preset.label),
        family: preset.family.clone(),
        edition: preset.edition.clone(),
        campaign: preset.campaign.clone(),
        difficulties: preset.difficulties.clone(),
        default_skill: preset.default_skill.clone(),
        unavailable: None,
        product_id: Some(preset.id.clone()),
        rules: Some(rules.to_string()),
        mode: Some(mode.to_string()),
    }
}

/// All native presets (campaigns plus mode variants).
pub fn native_presets(products: &[CatalogProduct], expected_ids: &[&str]) -> Vec<NativePreset> {
    let mut presets = campaign_presets(products, expected_ids);
    presets.extend(mode_presets(&presets.clone()));
    presets
}

// ---------------------------------------------------------------------------
// Preset resolution (`resolvePreset` in `startup-selection.ts`):
// difficulty/map/model/skill/renderer validation with the TS
// messages. Recipe assembly (`resolveLaunch`) stays host-bound;
// this module owns the launch-choice facts the draft carries.
// ---------------------------------------------------------------------------

/// Resolved preset facts for one launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetLaunch {
    pub product_id: String,
    pub map_id: String,
    pub character_model: String,
    pub skill: i64,
    pub mode: String,
    pub rules: String,
}

/// Mode-map name predicate for one rule set (`resolvePreset` in
/// TS: horde/deathball/tag/ctf fallbacks, case-insensitive).
pub fn mode_map_for_rules(rules: &str, playable: &[CatalogChoice]) -> Option<String> {
    let lower = |id: &str| id.to_ascii_lowercase();
    match rules {
        "horde" => playable
            .iter()
            .map(|choice| choice.id.clone())
            .find(|id| lower(id).contains("horde")),
        "deathball" => playable
            .iter()
            .map(|choice| choice.id.clone())
            .find(|id| lower(id).contains("dball")),
        "tag" => playable
            .iter()
            .map(|choice| choice.id.clone())
            .find(|id| {
                let segment = lower(id)
                    .rsplit('/')
                    .next()
                    .unwrap_or(id)
                    .to_string();
                segment.ends_with(".bsp")
                    && (segment.starts_with("q2dm")
                        || segment.starts_with("rdm")
                        || segment.starts_with("dm"))
            }),
        "ctf" => playable
            .iter()
            .map(|choice| choice.id.clone())
            .find(|id| {
                let segment = lower(id)
                    .rsplit('/')
                    .next()
                    .unwrap_or(id)
                    .to_string();
                segment.contains("ctf") && segment.ends_with(".bsp")
            }),
        _ => None,
    }
}

/// Preferred start map for a preset (`resolvePreset` chain:
/// mode map, arena, team-arena skirmish, authored start).
pub fn preferred_start_map(
    preset: &NativePreset,
    playable: &[CatalogChoice],
    authored_default: Option<&str>,
) -> Option<String> {
    preset
        .rules
        .as_deref()
        .and_then(|rules| mode_map_for_rules(rules, playable))
        .or_else(|| authored_default.map(str::to_string))
        .or_else(|| {
            if preset.family == "q1" {
                Some("maps/start.bsp".to_string())
            } else {
                None
            }
        })
}

/// Preferred character model for a preset family.
pub fn preferred_character_model(family: &str) -> &'static str {
    match family {
        "q1" => "player",
        "q2" => "male",
        _ => "sarge",
    }
}

/// Validate one preset launch (`resolvePreset` in TS).
/// `playable` is the product's playable-map table,
/// `models` the model table, and `arena_available` the arena
/// unlock gate for `arena_map` (Q3 baseq3 only).
pub fn resolve_preset(
    presets: &[NativePreset],
    id: &str,
    difficulty: Option<i64>,
    arena_map: Option<&str>,
    arena_available: bool,
    playable: &[CatalogChoice],
    authored_default: Option<&str>,
    models: &[CatalogChoice],
    renderer: &str,
) -> Result<PresetLaunch, String> {
    let selected = presets
        .iter()
        .find(|preset| preset.id == id)
        .ok_or_else(|| format!("Installed official campaign preset unavailable: {id}"))?;
    if let Some(reason) = &selected.unavailable {
        return Err(reason.clone());
    }
    let level = difficulty
        .or_else(|| selected.default_skill.parse::<i64>().ok())
        .unwrap_or(0);
    if !selected
        .difficulties
        .iter()
        .any(|choice| choice.id.parse::<i64>().ok() == Some(level))
    {
        return Err("Invalid preset difficulty".to_string());
    }
    if arena_map.is_some() && (!arena_available) {
        return Err("That arena is not unlocked in this profile.".to_string());
    }
    let preferred = arena_map
        .map(str::to_string)
        .or_else(|| preferred_start_map(selected, playable, authored_default));
    let map = playable
        .iter()
        .find(|choice| {
            preferred
                .as_ref()
                .is_some_and(|target| choice.id.to_ascii_lowercase() == target.to_ascii_lowercase())
        });
    let map = match map {
        Some(choice) if choice.unavailable.is_none() => choice.id.clone(),
        Some(choice) => return Err(format!("{}: {}", selected.label, choice.unavailable.as_deref().unwrap_or("unavailable"))),
        None => {
            return Err(format!(
                "{}: authored campaign start map is unavailable",
                selected.label
            ))
        }
    };
    let character_model = preferred_character_model(&selected.family);
    let model = models
        .iter()
        .find(|choice| choice.id == character_model);
    match model {
        Some(choice) if choice.unavailable.is_none() => {}
        _ => {
            return Err(format!(
                "{}: native {character_model} model is unavailable",
                selected.label
            ))
        }
    }
    if renderer != "gl" && renderer != "cpu" {
        return Err("Invalid renderer selection".to_string());
    }
    let skill = if selected.family == "q3" { 1 } else { level };
    if !(0..=3).contains(&skill) {
        return Err("Invalid campaign difficulty".to_string());
    }
    Ok(PresetLaunch {
        product_id: selected.product_id.clone().unwrap_or_else(|| selected.id.clone()),
        map_id: map,
        character_model: character_model.to_string(),
        skill,
        mode: selected.mode.clone().unwrap_or_else(|| "singleplayer".to_string()),
        rules: selected.rules.clone().unwrap_or_else(|| "standard".to_string()),
    })
}

/// Team-arena skirmish plan gate (`planTeamArenaSkirmish` in
/// `team-arena-skirmish.ts`: missionpack campaign, levels 1-5).
pub fn team_arena_skirmish_planned(campaign: &str, level: i64) -> bool {
    campaign == "missionpack" && (1..=5).contains(&level)
}

// ---------------------------------------------------------------------------
// Menu state (`StartupMenu` in `startup-menu.ts`): status/busy,
// paging, native family/edition drafts, and the hosting draft.
// The controller binding stays host-bound; this owns the drafts
// `draw`/`input` read.
// ---------------------------------------------------------------------------

/// Monster field selector (`monsterField` in `StartupMenu`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MonsterField {
    None,
    Source,
    Class(Option<String>),
}

/// Session hosting draft (`hostDraft` + `hostPort`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostingDraft {
    pub kind: String,
    pub port_text: String,
}

impl Default for HostingDraft {
    fn default() -> Self {
        HostingDraft {
            kind: "offline".to_string(),
            port_text: "27910".to_string(),
        }
    }
}

/// Live startup-menu state (the draft half of `StartupMenu`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupMenuState {
    pub status: String,
    pub busy: bool,
    pub field: String,
    pub page: i64,
    pub monster_field: MonsterField,
    pub save_page: i64,
    pub campaign_page: i64,
    pub native_family: String,
    pub native_edition: String,
    pub native_skill: String,
    pub native_arena: Option<String>,
    pub host: HostingDraft,
}

impl Default for StartupMenuState {
    fn default() -> Self {
        StartupMenuState {
            status: String::new(),
            busy: false,
            field: "product".to_string(),
            page: 0,
            monster_field: MonsterField::None,
            save_page: 0,
            campaign_page: 0,
            native_family: "q1".to_string(),
            native_edition: "classic".to_string(),
            native_skill: "1".to_string(),
            native_arena: None,
            host: HostingDraft::default(),
        }
    }
}

impl StartupMenuState {
    /// `setStatus` in `startup-menu.ts`.
    pub fn set_status(&mut self, text: &str, busy: bool) {
        self.status = text.to_string();
        self.busy = busy;
    }

    /// `isBusy` gate (`input` returns handled while busy).
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Choice paging (`prepareChoicePage(page * 7, 7)`).
    pub fn choice_page_window(&self) -> (i64, i64) {
        choice_page_window(self.page)
    }

    /// Campaign paging (`perPage = 8 - offset`).
    pub fn campaign_per_page(&self, has_toggle: bool) -> i64 {
        campaign_per_page(has_toggle)
    }

    /// Save-list paging (5 rows per page).
    pub fn save_page_count(&self, row_count: usize) -> i64 {
        save_page_count(row_count)
    }
}

/// Choice page window (`page * 7`, count 7).
pub fn choice_page_window(page: i64) -> (i64, i64) {
    (page * 7, 7)
}

/// Campaign page size (8 minus the edition-toggle row).
pub fn campaign_per_page(has_toggle: bool) -> i64 {
    if has_toggle { 7 } else { 8 }
}

/// Save page count (5 rows per page).
pub fn save_page_count(row_count: usize) -> i64 {
    ((row_count as i64 + 4) / 5).max(1)
}

/// Builder dropdown visible rows (8 ungrouped, 7 with edition).
pub fn dropdown_visible(has_edition: bool) -> i64 {
    if has_edition { 7 } else { 8 }
}

/// Clamp a builder-dropdown scroll offset.
pub fn clamp_scroll(offset: i64, total: i64, visible: i64) -> i64 {
    offset.clamp(0, total.saturating_sub(visible).max(0))
}

// ---------------------------------------------------------------------------
// Catalog loading (`createStartupSelection` in
// `startup-selection.ts`): choice tables per product over the
// corpus tree (`discover_*_live` kernels in `app_ui_frontend`).
// ---------------------------------------------------------------------------

/// Choice tables for one product.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogTables {
    pub product_id: String,
    pub maps: Vec<SelectionChoice>,
    pub models: Vec<SelectionChoice>,
    pub skins: Vec<SelectionChoice>,
}

/// Load choice tables for every installed product.
pub fn load_catalog_tables(
    corpus_root: &str,
    products: &[CatalogProduct],
) -> Vec<CatalogTables> {
    products
        .iter()
        .map(|product| CatalogTables {
            product_id: product.id.clone(),
            maps: discover_map_choices_live(corpus_root, &product.id),
            models: discover_model_choices_live(corpus_root, &product.id),
            skins: discover_skin_choices_live(corpus_root, &product.id),
        })
        .collect()
}

impl CatalogProduct {
    /// Family enum for draft projection.
    pub fn family_enum(&self) -> GameFamily {
        match self.family.as_str() {
            "q2" => GameFamily::Q2,
            "q3" => GameFamily::Q3,
            _ => GameFamily::Q1,
        }
    }

    /// Draft rows must stay non-empty when no content remains
    /// (`refreshCatalog` in `startup-selection.ts`).
    pub fn no_installed_content_error(installed: usize) -> Option<String> {
        if installed == 0 {
            Some("No installed game content remains".to_string())
        } else {
            None
        }
    }
}

