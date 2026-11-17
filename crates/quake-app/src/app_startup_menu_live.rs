// NEEDS-LIB-REGISTRATION: pub mod app_startup_menu_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup menu live layer.
//! Port of `src/app/bootstrap/startup-menu.ts` (`StartupMenu`,
//! `StartupMenuOptions`, menu registration, `draw` titles,
//! `ensureActiveMenu`, `setStatus`/`isBusy`, input guards,
//! constructor control facts for the main/library/native/
//! hosting/options/load menus, `nativeCampaigns`) and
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
/// `q1_protocol` carries the selected protocol version
/// (15/666/999); the `Q1ProtocolIdentity` profile construction
/// (`defaultNetQuakeProfile`) stays host/network-side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostingDraft {
    pub kind: String,
    pub port: i64,
    pub q1_protocol: Option<i64>,
    pub port_text: String,
}

impl Default for HostingDraft {
    fn default() -> Self {
        HostingDraft {
            kind: "offline".to_string(),
            port: 27910,
            q1_protocol: None,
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
    /// Picked preset id (`nativePreset?.id` in TS).
    pub native_preset: Option<String>,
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
            native_preset: None,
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

// ---------------------------------------------------------------------------
// Constructor control facts (`register(...)` lists in
// `startup-menu.ts`): `button`/`back` geometry and the per-menu
// button tables for main, library, native family/campaign/
// difficulty, hosting, options, and load. The controller and
// the activation callbacks stay host-bound; the state writes
// each activation performs are the `pick_*`/`open_*`
// transitions on [`StartupMenuState`], and `fit` truncation
// stays with the host text measure (labels here are untruncated).
// ---------------------------------------------------------------------------

/// Menu control rectangle (`UiControl.rect` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// `button` rect in `startup-menu.ts` (row pitch 33, y from 114).
pub fn button_rect(row: i64, wide: bool) -> MenuRect {
    MenuRect {
        x: 64,
        y: 114 + row * 33,
        width: if wide { 512 } else { 224 },
        height: 29,
    }
}

/// `menuRow` defaults in `ui/common/layout.ts` (y from 92, 28 high).
pub fn menu_row_rect(index: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y: 92 + index * 28,
        width: 512,
        height: 28,
    }
}

/// One startup button (`button` in `startup-menu.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuButton {
    /// Control id (`ui:startup:{id}`).
    pub id: String,
    pub label: String,
    pub rect: MenuRect,
    pub enabled: bool,
}

/// `button` in `startup-menu.ts`: enabled unless busy.
pub fn startup_button(busy: bool, id: &str, label: &str, row: i64, wide: bool) -> MenuButton {
    MenuButton {
        id: format!("ui:startup:{id}"),
        label: label.to_string(),
        rect: button_rect(row, wide),
        enabled: !busy,
    }
}

/// `back` in `startup-menu.ts`: wide button at row 9 closing the menu.
pub fn back_button(busy: bool) -> MenuButton {
    startup_button(busy, "back", "Back", 9, true)
}

/// All-options root (`menu:settings:root`).
pub const SETTINGS_ROOT_MENU: &str = "menu:settings:root";
/// Base-arena selection page (`menu:library:arena-selection`).
pub const ARENA_SELECTION_MENU: &str = "menu:library:arena-selection";
/// Status while base arenas load (`Loading arenas...`).
pub const LOADING_ARENAS_STATUS: &str = "Loading arenas...";

/// Library page menu id (`menu:library:{name}`).
pub fn library_page_menu(name: &str) -> String {
    format!("menu:library:{name}")
}

/// Library pages the constructor can register (name, label),
/// in registration order.
pub const LIBRARY_PAGES: [(&str, &str); 6] = [
    ("addons", "Add-ons — Quaddicted"),
    ("demos", "Demos"),
    ("movies", "Movies"),
    ("configurations", "Configurations"),
    ("server-profiles", "Server profiles"),
    ("player-progress", "Achievements and progress"),
];

/// Main-menu buttons: the library entry (and the quit row)
/// depends on whether any library service was supplied.
pub fn main_menu_buttons(busy: bool, has_libraries: bool) -> Vec<MenuButton> {
    let mut buttons = vec![
        startup_button(busy, "native", "Play a game", 0, false),
        startup_button(busy, "load", "Load Game", 1, false),
        startup_button(busy, "options", "Options", 2, false),
    ];
    if has_libraries {
        buttons.push(startup_button(busy, "library", "Library", 3, false));
    }
    buttons.push(startup_button(busy, "quit", "Quit", if has_libraries { 4 } else { 3 }, false));
    buttons
}

/// Library-menu buttons for the registered pages present
/// (names from [`LIBRARY_PAGES`]), plus back.
pub fn library_menu_buttons(busy: bool, present: &[&str]) -> Vec<MenuButton> {
    let mut buttons: Vec<MenuButton> = LIBRARY_PAGES
        .iter()
        .filter(|(name, _)| present.contains(name))
        .enumerate()
        .map(|(index, (name, label))| {
            startup_button(busy, &format!("library:{name}"), label, index as i64, true)
        })
        .collect();
    buttons.push(back_button(busy));
    buttons
}

/// Native family games (family, button label); the Q3 entry
/// reads `Quake III` here, unlike [`family_label`].
pub const NATIVE_FAMILY_GAMES: [(&str, &str); 3] =
    [("q1", "Quake"), ("q2", "Quake II"), ("q3", "Quake III")];

/// A family button is enabled when any preset offers that family.
pub fn native_family_enabled(busy: bool, presets: &[NativePreset], family: &str) -> bool {
    !busy && presets.iter().any(|preset| preset.family == family)
}

/// Native-family menu buttons, plus `Custom game` and back.
pub fn native_family_buttons(busy: bool, presets: &[NativePreset]) -> Vec<MenuButton> {
    let mut buttons: Vec<MenuButton> = NATIVE_FAMILY_GAMES
        .iter()
        .enumerate()
        .map(|(index, (family, label))| MenuButton {
            enabled: native_family_enabled(busy, presets, family),
            ..startup_button(busy, &format!("game:{family}"), label, index as i64, true)
        })
        .collect();
    buttons.push(startup_button(busy, "custom", "Custom game", 3, true));
    buttons.push(back_button(busy));
    buttons
}

/// `nativeCampaigns` in `startup-menu.ts`: unified by title —
/// the edition toggle picks the variant of each title, it
/// never changes which titles are listed.
pub fn native_campaigns(
    presets: &[NativePreset],
    family: &str,
    edition: &str,
) -> Vec<NativePreset> {
    let mut variants: Vec<(String, Vec<NativePreset>)> = Vec::new();
    for preset in presets {
        if preset.family != family {
            continue;
        }
        match variants.iter_mut().find(|(label, _)| *label == preset.label) {
            Some((_, list)) => list.push(preset.clone()),
            None => variants.push((preset.label.clone(), vec![preset.clone()])),
        }
    }
    variants
        .into_iter()
        .filter_map(|(_, list)| {
            list.iter()
                .find(|preset| preset.edition == edition)
                .or_else(|| list.first())
                .cloned()
        })
        .collect()
}

/// Whether the family offers both editions (edition toggle shown).
pub fn campaign_has_edition_toggle(presets: &[NativePreset], family: &str) -> bool {
    let by_family = |edition: &str| {
        presets
            .iter()
            .any(|preset| preset.family == family && preset.edition == edition)
    };
    by_family("classic") && by_family("rerelease")
}

/// Edition toggle label (`> Classic` when current).
pub fn edition_toggle_label(current: &str, edition: &str) -> String {
    format!(
        "{}{}",
        if current == edition { "> " } else { "" },
        if edition == "classic" { "Classic" } else { "Rerelease" }
    )
}

/// Edition toggle rect (overrides the row-0 button rect).
pub fn edition_toggle_rect(index: i64) -> MenuRect {
    MenuRect {
        x: if index == 0 { 64 } else { 328 },
        y: 114,
        width: 248,
        height: 29,
    }
}

/// Campaign page count (`Math.max(1, Math.ceil(len / perPage))`).
pub fn campaign_pages(campaign_count: usize, has_toggle: bool) -> i64 {
    let per_page = campaign_per_page(has_toggle);
    ((campaign_count as i64 + per_page - 1) / per_page).max(1)
}

/// Campaign button label (unavailable suffix, before `fit`).
pub fn preset_button_label(preset: &NativePreset) -> String {
    format!(
        "{}{}",
        preset.label,
        if preset.unavailable.is_none() { "" } else { " (unavailable)" }
    )
}

/// `More campaigns (page/pages)` paging button label.
pub fn more_campaigns_label(page: i64, pages: i64) -> String {
    format!("More campaigns ({}/{pages})", page + 1)
}

/// First unavailable note drawn under the campaign list
/// (`draw` in `startup-menu.ts`; empty reasons draw nothing).
pub fn campaign_unavailable_note(campaigns: &[NativePreset]) -> Option<String> {
    campaigns
        .iter()
        .find(|preset| preset.unavailable.is_some())
        .and_then(|preset| preset.unavailable.clone())
        .filter(|reason| !reason.is_empty())
}

/// Native-campaign menu buttons. Like the TS closure, this
/// clamps `state.campaign_page` into the page range; campaign
/// buttons come first, then the edition toggle, the paging
/// button (when more than one page), and back.
pub fn campaign_menu_buttons(
    state: &mut StartupMenuState,
    presets: &[NativePreset],
) -> Vec<MenuButton> {
    let has_toggle = campaign_has_edition_toggle(presets, &state.native_family);
    let offset: i64 = if has_toggle { 1 } else { 0 };
    let campaigns = native_campaigns(presets, &state.native_family, &state.native_edition);
    let per_page = campaign_per_page(has_toggle);
    let pages = campaign_pages(campaigns.len(), has_toggle);
    state.campaign_page = state.campaign_page.min(pages - 1);
    let start = (state.campaign_page * per_page).max(0) as usize;
    let mut buttons: Vec<MenuButton> = campaigns
        .iter()
        .skip(start)
        .take(per_page as usize)
        .enumerate()
        .map(|(index, preset)| MenuButton {
            enabled: !state.busy && preset.unavailable.is_none(),
            ..startup_button(
                state.busy,
                &format!("preset:{}", preset.id),
                &preset_button_label(preset),
                offset + index as i64,
                true,
            )
        })
        .collect();
    if has_toggle {
        for (index, edition) in ["classic", "rerelease"].iter().enumerate() {
            buttons.push(MenuButton {
                rect: edition_toggle_rect(index as i64),
                ..startup_button(
                    state.busy,
                    &format!("edition-{edition}"),
                    &edition_toggle_label(&state.native_edition, edition),
                    0,
                    true,
                )
            });
        }
    }
    if pages > 1 {
        buttons.push(startup_button(
            state.busy,
            "campaign-page",
            &more_campaigns_label(state.campaign_page, pages),
            8,
            true,
        ));
    }
    buttons.push(back_button(state.busy));
    buttons
}

/// Result of picking a campaign preset: open difficulty
/// directly, or load base arenas first (`q3-baseq3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampaignPick {
    OpenDifficulty,
    LoadArenas,
}

/// Difficulty button label (`> Normal` when current).
pub fn difficulty_button_label(native_skill: &str, difficulty: &CatalogChoice) -> String {
    format!(
        "{}{}",
        if native_skill == difficulty.id { "> " } else { "" },
        difficulty.label
    )
}

/// Difficulty subtitle drawn over the difficulty menu
/// (`draw`: Q3 shows the title alone, others add the edition).
pub fn difficulty_subtitle(preset: &NativePreset) -> String {
    if preset.family == "q3" {
        preset.label.clone()
    } else {
        format!(
            "{} · {}",
            preset.label,
            if preset.edition == "rerelease" { "Rerelease" } else { "Classic" }
        )
    }
}

/// Team-arena sides on the difficulty menu (side, label).
pub const TEAM_ARENA_SIDES: [(&str, &str); 2] = [("player", "Your team"), ("opponent", "Opponent")];

/// Team rows only appear for `q3-missionpack` with a
/// team-arena service supplied.
pub fn team_arena_rows_visible(preset_id: &str, has_team_arena: bool) -> bool {
    preset_id == "q3-missionpack" && has_team_arena
}

/// One team-arena choice row (control facts; choices and the
/// selected team stay with the host team-arena service).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamArenaChoiceRow {
    pub id: String,
    pub label: String,
    pub rect: MenuRect,
    pub enabled: bool,
}

/// Team-arena choice rows (`menuRow(index + 5)`, enabled unless busy).
pub fn team_arena_choice_rows(busy: bool) -> Vec<TeamArenaChoiceRow> {
    TEAM_ARENA_SIDES
        .iter()
        .enumerate()
        .map(|(index, (side, label))| TeamArenaChoiceRow {
            id: format!("ui:startup:team:{side}"),
            label: label.to_string(),
            rect: menu_row_rect(index as i64 + 5),
            enabled: !busy,
        })
        .collect()
}

/// `Play` is enabled with an available preset and a play handler.
pub fn play_preset_enabled(busy: bool, preset: &NativePreset, has_play_preset: bool) -> bool {
    !busy && preset.unavailable.is_none() && has_play_preset
}

/// `Number(this.nativeSkill)` for the play call (empty/invalid
/// text reads as 0, as `Number("")` does).
pub fn play_preset_skill(native_skill: &str) -> i64 {
    native_skill.trim().parse::<i64>().unwrap_or(0)
}

/// Difficulty-menu buttons: back alone with no picked preset,
/// otherwise difficulties, `Play` at row 7, and back. Team
/// choice rows are separate ([`team_arena_choice_rows`]).
pub fn difficulty_menu_buttons(
    state: &StartupMenuState,
    preset: Option<&NativePreset>,
    has_play_preset: bool,
) -> Vec<MenuButton> {
    let Some(preset) = preset else {
        return vec![back_button(state.busy)];
    };
    let mut buttons: Vec<MenuButton> = preset
        .difficulties
        .iter()
        .enumerate()
        .map(|(index, difficulty)| MenuButton {
            enabled: !state.busy && difficulty.unavailable.is_none(),
            ..startup_button(
                state.busy,
                &format!("difficulty:{}", difficulty.id),
                &difficulty_button_label(&state.native_skill, difficulty),
                index as i64,
                true,
            )
        })
        .collect();
    buttons.push(MenuButton {
        enabled: play_preset_enabled(state.busy, preset, has_play_preset),
        ..startup_button(state.busy, "play-preset", "Play", 7, true)
    });
    buttons.push(back_button(state.busy));
    buttons
}

impl StartupMenuState {
    /// Main `Play a game`: clear status, open the family menu.
    pub fn open_native_family(&mut self) -> &'static str {
        self.status.clear();
        STARTUP_NATIVE_FAMILY_MENU
    }

    /// Main `Load Game`: reset save paging, open the load menu
    /// (the host then refreshes saves).
    pub fn open_load(&mut self) -> &'static str {
        self.save_page = 0;
        STARTUP_LOAD_MENU
    }

    /// Picking a native family: store it, reset campaign
    /// paging and status, open the campaign menu.
    pub fn pick_native_family(&mut self, family: &str) -> &'static str {
        self.native_family = family.to_string();
        self.campaign_page = 0;
        self.status.clear();
        STARTUP_NATIVE_CAMPAIGN_MENU
    }

    /// Family-menu `Custom game`: clear status, open the builder.
    pub fn pick_custom_game(&mut self) -> &'static str {
        self.status.clear();
        STARTUP_SESSION_MENU
    }

    /// Edition toggle: store the edition, reset paging/status.
    pub fn pick_edition(&mut self, edition: &str) {
        self.native_edition = edition.to_string();
        self.campaign_page = 0;
        self.status.clear();
    }

    /// `More campaigns`: advance one page, wrapping.
    pub fn next_campaign_page(&mut self, pages: i64) {
        self.campaign_page = (self.campaign_page + 1) % pages.max(1);
    }

    /// Picking a campaign preset: adopt its default skill,
    /// clear the arena, then open difficulty — except
    /// `q3-baseq3`, which loads arenas under a busy status.
    pub fn pick_campaign_preset(&mut self, preset: &NativePreset) -> CampaignPick {
        self.native_preset = Some(preset.id.clone());
        self.native_skill = preset.default_skill.clone();
        self.native_arena = None;
        self.status.clear();
        if preset.id != "q3-baseq3" {
            CampaignPick::OpenDifficulty
        } else {
            self.set_status(LOADING_ARENAS_STATUS, true);
            CampaignPick::LoadArenas
        }
    }

    /// Arenas loaded: clear the busy status, open arena selection.
    pub fn arenas_loaded(&mut self) -> &'static str {
        self.set_status("", false);
        ARENA_SELECTION_MENU
    }

    /// Arena chosen: store the map, open difficulty.
    pub fn pick_arena(&mut self, map: &str) -> &'static str {
        self.native_arena = Some(map.to_string());
        STARTUP_NATIVE_DIFFICULTY_MENU
    }

    /// Picking a difficulty stores its id as the native skill.
    pub fn pick_difficulty(&mut self, id: &str) {
        self.native_skill = id.to_string();
    }

    /// `playPreset(preset.id, Number(nativeSkill), nativeArena)`.
    pub fn play_preset_call(&self, preset: &NativePreset) -> (String, i64, Option<String>) {
        (
            preset.id.clone(),
            play_preset_skill(&self.native_skill),
            self.native_arena.clone(),
        )
    }

    /// `Older saves`: advance one save page, wrapping.
    pub fn next_save_page(&mut self, pages: i64) {
        self.save_page = (self.save_page + 1) % pages.max(1);
    }
}

/// `resumeServerBrowser`: reopen the browser when one exists.
pub fn resume_server_browser(has_browser: bool) -> Option<&'static str> {
    has_browser.then_some(STARTUP_BROWSER_MENU)
}

/// `resumeDisplayOptions`: options opened under display.
pub fn resume_display_options() -> [&'static str; 2] {
    [STARTUP_OPTIONS_MENU, STARTUP_DISPLAY_MENU]
}

// ---------------------------------------------------------------------------
// Hosting menu (`register(hostingMenu, ...)`): connections
// choice, port text entry, Q1 protocol choice, the disabled
// rules note, and apply. `setHosting` validation/application
// stays with the draft (`app_ui_frontend::Hosting`); these are
// the control facts and draft writes the menu performs.
// ---------------------------------------------------------------------------

/// `Connections` choices (kind, label).
pub const HOST_KIND_CHOICES: [(&str, &str); 3] = [
    ("offline", "Local only"),
    ("native-server", "Native game clients"),
    ("unified-server", "This client: mixed games"),
];

/// Accepted hosting kinds (others are ignored on select).
pub fn host_kind_valid(kind: &str) -> bool {
    matches!(kind, "offline" | "native-server" | "unified-server")
}

/// Port text-entry length cap (`maximumLength: 5`).
pub const HOST_PORT_MAX_LENGTH: usize = 5;

/// The port entry is enabled only while hosting (not offline).
pub fn host_port_enabled(busy: bool, kind: &str) -> bool {
    !busy && kind != "offline"
}

/// `Quake protocol` choices (version, label).
pub const Q1_PROTOCOL_CHOICES: [(i64, &str); 3] =
    [(15, "NetQuake (15)"), (666, "FitzQuake (666)"), (999, "RMQ (999)")];

/// Accepted Q1 protocol select ids (others are ignored).
pub fn q1_protocol_valid(id: &str) -> bool {
    matches!(id, "15" | "666" | "999")
}

/// The protocol choice shows for native hosting with a
/// Q1 protocol draft.
pub fn q1_protocol_visible(kind: &str, has_q1_protocol: bool) -> bool {
    kind == "native-server" && has_q1_protocol
}

/// Selected protocol id (`String(q1Protocol?.version ?? 15)`).
pub fn q1_protocol_selected(version: Option<i64>) -> String {
    version.unwrap_or(15).to_string()
}

/// Disabled rules-note label: singleplayer hosting coerces the
/// mode (Q3 to deathmatch, others to co-op); anything else
/// points at the Combat rows.
pub fn host_mode_label(mode: &str, kind: &str, family: &str) -> &'static str {
    if mode == "singleplayer" && kind != "offline" {
        if family == "q3" {
            "Uses Deathmatch. Change rules in Combat."
        } else {
            "Uses Co-op. Change rules in Combat."
        }
    } else {
        "Choose game rules and difficulty in Combat."
    }
}

/// Port handed to `setHosting` on apply: the draft port
/// offline, else `Number(hostPort)` (empty text reads as 0;
/// non-numeric text yields `None`, where `setHosting` throws).
pub fn host_apply_port(kind: &str, draft_port: i64, port_text: &str) -> Option<i64> {
    if kind == "offline" {
        Some(draft_port)
    } else {
        let text = port_text.trim();
        if text.is_empty() {
            Some(0)
        } else {
            text.parse::<i64>().ok()
        }
    }
}

/// Hosting-menu buttons: the disabled rules note (row 3),
/// `Apply` (row 4), and back. The choice/text rows above
/// them are [`HOST_KIND_CHOICES`] and the port/protocol facts.
pub fn hosting_menu_buttons(busy: bool, mode_label: &str) -> Vec<MenuButton> {
    vec![
        MenuButton {
            enabled: false,
            ..startup_button(busy, "host-mode", mode_label, 3, true)
        },
        startup_button(busy, "host-apply", "Apply", 4, true),
        back_button(busy),
    ]
}

impl StartupMenuState {
    /// `Connections` select: only the three kinds stick.
    pub fn set_host_kind(&mut self, kind: &str) {
        if host_kind_valid(kind) {
            self.host.kind = kind.to_string();
        }
    }

    /// Port text entry change.
    pub fn set_host_port_text(&mut self, value: &str) {
        self.host.port_text = value.to_string();
    }

    /// `Quake protocol` select: 15/666/999 store the version
    /// (profile construction stays host-side).
    pub fn set_q1_protocol(&mut self, id: &str) {
        if q1_protocol_valid(id) {
            self.host.q1_protocol = id.parse::<i64>().ok();
        }
    }

    /// Port for the apply call (see [`host_apply_port`]).
    pub fn host_apply_port(&self) -> Option<i64> {
        host_apply_port(&self.host.kind, self.host.port, &self.host.port_text)
    }
}

/// Options-menu buttons: display/sound/controls always,
/// accessibility only with an accessibility setting binding,
/// all-options always, LLM only with an LLM service — rows
/// keep their fixed numbers, leaving gaps when absent.
pub fn options_menu_buttons(busy: bool, has_accessibility: bool, has_llm: bool) -> Vec<MenuButton> {
    let mut buttons = vec![
        startup_button(busy, "display", "Display", 0, true),
        startup_button(busy, "sound", "Sound", 1, true),
        startup_button(busy, "controls", "Controls", 2, true),
    ];
    if has_accessibility {
        buttons.push(startup_button(busy, "accessibility", "Accessibility", 3, true));
    }
    buttons.push(startup_button(busy, "all-options", "All options", 4, true));
    if has_llm {
        buttons.push(startup_button(busy, "llm", "LLM options", 5, true));
    }
    buttons.push(back_button(busy));
    buttons
}

// ---------------------------------------------------------------------------
// Load menu (`register(loadMenu, ...)`): five saves per page
// over the host save list (`app_startup_saves` rows mapped to
// [`LoadSaveView`]), `Older saves` paging, refresh, back.
// ---------------------------------------------------------------------------

/// Save row subset the load menu reads (`StartupSaveRow`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadSaveView {
    pub id: String,
    pub label: String,
    pub map: String,
    pub unavailable: Option<String>,
}

/// Save button label (`{label}  -  {map}`, before `fit`).
pub fn save_button_label(label: &str, map: &str) -> String {
    format!("{label}  -  {map}")
}

/// Save button rect (overrides the row rect; pitch 46).
pub fn save_row_rect(index: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y: 118 + index * 46,
        width: 512,
        height: 42,
    }
}

/// Empty-list text drawn on the load menu (`draw`).
pub const NO_SAVES_TEXT: (&str, &str) = ("No saved games", "Your saved games will appear here.");

/// Load-menu buttons. Like the TS closure, this clamps
/// `state.save_page`; `Older saves` (row 7) appears past one
/// page, `Refresh` sits at row 8, then back.
pub fn load_menu_buttons(state: &mut StartupMenuState, saves: &[LoadSaveView]) -> Vec<MenuButton> {
    let pages = save_page_count(saves.len());
    state.save_page = state.save_page.min(pages - 1);
    let start = (state.save_page * 5).max(0) as usize;
    let mut buttons: Vec<MenuButton> = saves
        .iter()
        .skip(start)
        .take(5)
        .enumerate()
        .map(|(index, save)| MenuButton {
            rect: save_row_rect(index as i64),
            enabled: save.unavailable.is_none() && !state.busy,
            ..startup_button(
                state.busy,
                &format!("save:{}", save.id),
                &save_button_label(&save.label, &save.map),
                index as i64,
                true,
            )
        })
        .collect();
    if pages > 1 {
        buttons.push(startup_button(state.busy, "older-saves", "Older saves", 7, true));
    }
    buttons.push(startup_button(state.busy, "refresh-saves", "Refresh", 8, true));
    buttons.push(back_button(state.busy));
    buttons
}

/// Mouse-wheel save paging (`input` load-menu leg): wheel
/// up (`delta_y < 0`) advances, clamped to the page range.
pub fn wheel_save_page(page: i64, row_count: usize, delta_y: i64) -> i64 {
    let last = ((row_count as i64 + 4) / 5) - 1;
    (page + if delta_y < 0 { 1 } else { -1 }).clamp(0, last.max(0))
}

