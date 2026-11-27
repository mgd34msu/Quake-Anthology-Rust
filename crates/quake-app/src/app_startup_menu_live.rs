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
    SelectionChoice, SelectionRow, STARTUP_BROWSER_DETAILS_MENU, STARTUP_BROWSER_FILTERS_MENU,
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
        MenuRegistration {
            id: STARTUP_MAIN_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_LIBRARY_MENU,
            owner: MenuOwner::Library,
        },
        MenuRegistration {
            id: STARTUP_NATIVE_FAMILY_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_NATIVE_CAMPAIGN_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_NATIVE_DIFFICULTY_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_SESSION_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_HOSTING_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_OPTIONS_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_DISPLAY_MENU,
            owner: MenuOwner::Settings,
        },
        MenuRegistration {
            id: STARTUP_SOUND_MENU,
            owner: MenuOwner::StartupMenu,
        },
        MenuRegistration {
            id: STARTUP_CONTROLS_MENU,
            owner: MenuOwner::Settings,
        },
        MenuRegistration {
            id: STARTUP_ACCESSIBILITY_MENU,
            owner: MenuOwner::Settings,
        },
        MenuRegistration {
            id: STARTUP_BROWSER_MENU,
            owner: MenuOwner::ServerBrowser,
        },
        MenuRegistration {
            id: STARTUP_BROWSER_FILTERS_MENU,
            owner: MenuOwner::ServerBrowser,
        },
        MenuRegistration {
            id: STARTUP_BROWSER_DETAILS_MENU,
            owner: MenuOwner::ServerBrowser,
        },
        MenuRegistration {
            id: STARTUP_SELECT_MENU,
            owner: MenuOwner::Selection,
        },
        MenuRegistration {
            id: STARTUP_ROSTER_MENU,
            owner: MenuOwner::Selection,
        },
        MenuRegistration {
            id: STARTUP_LOAD_MENU,
            owner: MenuOwner::Saves,
        },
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
            Some(reason) => {
                SelectionChoice::unavailable(self.id.clone(), self.label.clone(), reason.clone())
            }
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
                Some(first) => {
                    first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
                }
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
            modes.push(mode_variant(
                preset,
                "ctf",
                "Capture the Flag",
                "deathmatch",
            ));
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
        "tag" => playable.iter().map(|choice| choice.id.clone()).find(|id| {
            let segment = lower(id).rsplit('/').next().unwrap_or(id).to_string();
            segment.ends_with(".bsp")
                && (segment.starts_with("q2dm")
                    || segment.starts_with("rdm")
                    || segment.starts_with("dm"))
        }),
        "ctf" => playable.iter().map(|choice| choice.id.clone()).find(|id| {
            let segment = lower(id).rsplit('/').next().unwrap_or(id).to_string();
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
    let map = playable.iter().find(|choice| {
        preferred
            .as_ref()
            .is_some_and(|target| choice.id.eq_ignore_ascii_case(target))
    });
    let map = match map {
        Some(choice) if choice.unavailable.is_none() => choice.id.clone(),
        Some(choice) => {
            return Err(format!(
                "{}: {}",
                selected.label,
                choice.unavailable.as_deref().unwrap_or("unavailable")
            ))
        }
        None => {
            return Err(format!(
                "{}: authored campaign start map is unavailable",
                selected.label
            ))
        }
    };
    let character_model = preferred_character_model(&selected.family);
    let model = models.iter().find(|choice| choice.id == character_model);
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
        product_id: selected
            .product_id
            .clone()
            .unwrap_or_else(|| selected.id.clone()),
        map_id: map,
        character_model: character_model.to_string(),
        skill,
        mode: selected
            .mode
            .clone()
            .unwrap_or_else(|| "singleplayer".to_string()),
        rules: selected
            .rules
            .clone()
            .unwrap_or_else(|| "standard".to_string()),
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

/// Open builder dropdown (`builderDropdown` in `StartupMenu`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuilderDropdownState {
    pub field: String,
    pub stage: String,
    pub scroll: i64,
    pub edition: Option<String>,
    pub collapsed: Vec<String>,
}

/// `dropdownOpenState` result in `startup-menu.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropdownOpenState {
    pub edition: Option<String>,
    pub collapsed: Vec<String>,
    pub scroll: i64,
}

/// One `dropdownEntries` row in `startup-menu.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropdownEntry {
    Header { group: String, expanded: bool },
    Choice(CatalogChoice),
}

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
    /// Open session builder dropdown (`builderDropdown`).
    pub builder_dropdown: Option<BuilderDropdownState>,
    /// Preview-focus arm flag (`builderPreviewFocusArmed`).
    pub builder_preview_focus_armed: bool,
    /// Bound gyro menu (`gyroMenu`, installed by `bindGyro`).
    pub gyro_menu: Option<String>,
    /// Bound binding menu (`bindingMenu`, installed by `bindInput`).
    pub binding_menu: Option<String>,
    /// Bound lobby menu (`lobbyMenu`).
    pub lobby_menu: Option<String>,
    /// Bound mod menu (`modsMenu`).
    pub mods_menu: Option<String>,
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
            builder_dropdown: None,
            builder_preview_focus_armed: false,
            gyro_menu: None,
            binding_menu: None,
            lobby_menu: None,
            mods_menu: None,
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
    if has_toggle {
        7
    } else {
        8
    }
}

/// Save page count (5 rows per page).
pub fn save_page_count(row_count: usize) -> i64 {
    ((row_count as i64 + 4) / 5).max(1)
}

/// Builder dropdown visible rows (8 ungrouped, 7 with edition).
pub fn dropdown_visible(has_edition: bool) -> i64 {
    if has_edition {
        7
    } else {
        8
    }
}

/// `StartupMenuOptions` in `startup-menu.ts`: host services the
/// constructor binds. Callbacks and service objects stay
/// host-bound; the presence flags are the registration contract
/// the button tables above already take as `has_*` arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupMenuOptions {
    pub seat: String,
    pub has_lobby: bool,
    pub has_sound: bool,
    pub has_llm: bool,
    pub has_clipboard: bool,
    pub has_turntable: bool,
    pub has_browser: bool,
    pub has_connect: bool,
    pub has_play_preset: bool,
    pub has_settings: bool,
    pub has_appearance: bool,
    pub has_team_arena: bool,
    pub has_libraries: bool,
}

impl Default for StartupMenuOptions {
    fn default() -> Self {
        StartupMenuOptions {
            seat: "seat:0".to_string(),
            has_lobby: false,
            has_sound: false,
            has_llm: false,
            has_clipboard: false,
            has_turntable: false,
            has_browser: false,
            has_connect: false,
            has_play_preset: false,
            has_settings: false,
            has_appearance: false,
            has_team_arena: false,
            has_libraries: false,
        }
    }
}

impl StartupMenuOptions {
    /// Library entry appears only with a libraries service.
    pub fn libraries_present(&self) -> bool {
        self.has_libraries
    }

    /// LLM row appears only with an LLM settings service.
    pub fn llm_present(&self) -> bool {
        self.has_llm
    }
}

/// `StartupMenu` in `startup-menu.ts`: the options plus the live
/// draft state. The native controller and service objects stay
/// host-bound; this owns the state writes the constructor's
/// activation callbacks perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupMenu {
    pub options: StartupMenuOptions,
    pub state: StartupMenuState,
}

impl StartupMenu {
    /// `new StartupMenu(options)`: fresh draft state.
    pub fn new(options: StartupMenuOptions) -> Self {
        StartupMenu {
            options,
            state: StartupMenuState::default(),
        }
    }

    /// `openLocalLobby`: reopen the bound lobby, if any.
    pub fn open_local_lobby(&self) -> Option<String> {
        self.state.lobby_menu.clone()
    }

    /// `openMain`: open the main menu.
    pub fn open_main(&self) -> &'static str {
        STARTUP_MAIN_MENU
    }

    /// `bindGyro`: remember a freshly registered gyro root.
    pub fn bind_gyro(&mut self, root: &str) {
        self.state.gyro_menu = Some(root.to_string());
    }

    /// `bindInput`: remember a freshly registered binding root.
    pub fn bind_input(&mut self, root: &str) {
        self.state.binding_menu = Some(root.to_string());
    }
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
pub fn load_catalog_tables(corpus_root: &str, products: &[CatalogProduct]) -> Vec<CatalogTables> {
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
    buttons.push(startup_button(
        busy,
        "quit",
        "Quit",
        if has_libraries { 4 } else { 3 },
        false,
    ));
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
        match variants
            .iter_mut()
            .find(|(label, _)| *label == preset.label)
        {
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
        if edition == "classic" {
            "Classic"
        } else {
            "Rerelease"
        }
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
        if preset.unavailable.is_none() {
            ""
        } else {
            " (unavailable)"
        }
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
        if native_skill == difficulty.id {
            "> "
        } else {
            ""
        },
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
            if preset.edition == "rerelease" {
                "Rerelease"
            } else {
                "Classic"
            }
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
pub const Q1_PROTOCOL_CHOICES: [(i64, &str); 3] = [
    (15, "NetQuake (15)"),
    (666, "FitzQuake (666)"),
    (999, "RMQ (999)"),
];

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
        buttons.push(startup_button(
            busy,
            "accessibility",
            "Accessibility",
            3,
            true,
        ));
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
        buttons.push(startup_button(
            state.busy,
            "older-saves",
            "Older saves",
            7,
            true,
        ));
    }
    buttons.push(startup_button(
        state.busy,
        "refresh-saves",
        "Refresh",
        8,
        true,
    ));
    buttons.push(back_button(state.busy));
    buttons
}

/// Mouse-wheel save paging (`input` load-menu leg): wheel
/// up (`delta_y < 0`) advances, clamped to the page range.
pub fn wheel_save_page(page: i64, row_count: usize, delta_y: i64) -> i64 {
    let last = ((row_count as i64 + 4) / 5) - 1;
    (page + if delta_y < 0 { 1 } else { -1 }).clamp(0, last.max(0))
}

// ---------------------------------------------------------------------------
// Session builder dropdowns (`variantKey`/`dropdownEntries`/
// `dropdownOpenState`/`stageChain`/`advanceStage`/`retreatStage` in
// `startup-menu.ts`): the picker flattens its choices into group
// headers plus entries; the edition toggle collapses variants of
// the same title to one row. Pure over the host-supplied choice
// table; row lookups and selection writes stay host-side.
// ---------------------------------------------------------------------------

/// `variantKey` in `startup-menu.ts`: edition-less choices key by
/// id, editioned variants by `group|label`.
pub fn variant_key(choice: &CatalogChoice) -> String {
    match &choice.edition {
        None => choice.id.clone(),
        Some(_) => format!("{}|{}", choice.group.as_deref().unwrap_or(""), choice.label),
    }
}

/// `editionVariant` in `startup-menu.ts`.
pub fn edition_variant<'a>(
    choices: &'a [CatalogChoice],
    choice: &CatalogChoice,
    edition: &str,
) -> Option<&'a CatalogChoice> {
    let key = variant_key(choice);
    choices.iter().find(|candidate| {
        candidate.edition.as_deref() == Some(edition) && variant_key(candidate) == key
    })
}

/// `dropdownEntries` in `startup-menu.ts`: ungrouped choices
/// first, then each group with its header (collapsed groups show
/// the header only). Editioned duplicates collapse to one entry.
pub fn dropdown_entries(
    choices: &[CatalogChoice],
    edition: Option<&str>,
    collapsed: &[String],
) -> Vec<DropdownEntry> {
    let mut visible: Vec<CatalogChoice> = Vec::new();
    for choice in choices {
        if choice.edition.is_none() {
            visible.push(choice.clone());
            continue;
        }
        let key = variant_key(choice);
        match visible.iter().position(|entry| variant_key(entry) == key) {
            None => visible.push(choice.clone()),
            Some(index) => {
                if edition.is_some_and(|active| choice.edition.as_deref() == Some(active)) {
                    visible[index] = choice.clone();
                }
            }
        }
    }
    let mut entries: Vec<DropdownEntry> = Vec::new();
    for choice in visible.iter().filter(|choice| choice.group.is_none()) {
        entries.push(DropdownEntry::Choice(choice.clone()));
    }
    let mut groups: Vec<String> = Vec::new();
    for choice in visible.iter().filter_map(|choice| choice.group.clone()) {
        if !groups.contains(&choice) {
            groups.push(choice);
        }
    }
    for group in groups {
        let expanded = !collapsed.contains(&group);
        entries.push(DropdownEntry::Header {
            group: group.clone(),
            expanded,
        });
        if expanded {
            for choice in visible
                .iter()
                .filter(|choice| choice.group.as_deref() == Some(group.as_str()))
            {
                entries.push(DropdownEntry::Choice(choice.clone()));
            }
        }
    }
    entries
}

/// `stageChain` in `startup-menu.ts`: staged pickers chain
/// deeper stages (Map set -> Map, Character -> model/skin/colors).
pub fn stage_chain(field: &str) -> Vec<String> {
    match field {
        "mapProduct" => vec!["mapProduct".to_string(), "map".to_string()],
        "character" => vec![
            "character".to_string(),
            "model".to_string(),
            "skin".to_string(),
            "topColor".to_string(),
            "bottomColor".to_string(),
        ],
        other => vec![other.to_string()],
    }
}

/// `dropdownOpenState` in `startup-menu.ts`: edition from the
/// current choice when both editions exist, collapsed groups are
/// every group but the current one, scroll anchored at the
/// selection's header when it fits under the header.
pub fn dropdown_open_state(choices: &[CatalogChoice], value: &str) -> DropdownOpenState {
    let current = choices.iter().find(|choice| choice.id == value);
    let mut editions: Vec<String> = Vec::new();
    for edition in choices.iter().filter_map(|choice| choice.edition.clone()) {
        if !editions.contains(&edition) {
            editions.push(edition);
        }
    }
    let edition = if editions.len() > 1 {
        Some(
            current
                .and_then(|choice| choice.edition.clone())
                .unwrap_or_else(|| "classic".to_string()),
        )
    } else {
        None
    };
    let mut groups: Vec<String> = Vec::new();
    for group in choices.iter().filter_map(|choice| choice.group.clone()) {
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    let collapsed: Vec<String> = groups
        .into_iter()
        .filter(|group| Some(group.as_str()) != current.and_then(|choice| choice.group.as_deref()))
        .collect();
    let entries = dropdown_entries(choices, edition.as_deref(), &collapsed);
    let visible = if edition.is_none() { 8 } else { 7 };
    let selected_index = entries
        .iter()
        .position(|entry| matches!(entry, DropdownEntry::Choice(choice) if choice.id == value))
        .unwrap_or(0) as i64;
    let mut header_index: i64 = -1;
    for index in (0..selected_index).rev() {
        if matches!(entries[index as usize], DropdownEntry::Header { .. }) {
            header_index = index;
            break;
        }
    }
    let anchored = if header_index >= 0 && selected_index - header_index < visible {
        header_index
    } else {
        selected_index
    };
    let max_scroll = (entries.len() as i64 - visible).max(0);
    DropdownOpenState {
        edition,
        collapsed,
        scroll: anchored.clamp(0, max_scroll),
    }
}

/// Fields whose dropdowns open beside the character viewer
/// (`characterAppearanceFields` in `startup-menu.ts`, shared with
/// `crate::scores::APPEARANCE_FIELDS`).
pub fn is_appearance_field(field: &str) -> bool {
    crate::scores::appearance_field(field)
}

/// `builderLayout` appearance-dropdown gate.
pub fn appearance_dropdown(stage: &str, has_turntable: bool) -> bool {
    has_turntable && is_appearance_field(stage)
}

/// `builderLayout` panel column: `-1` closed, `64` left,
/// `328` right (appearance pickers and most fields take the
/// right column, `movement`/`weapons` the left).
pub fn builder_panel_x(field: &str, appearance: bool, has_dropdown: bool) -> i64 {
    if !has_dropdown {
        return -1;
    }
    if appearance {
        return 64;
    }
    match field {
        "product" | "mapProduct" | "map" | "enemies" | "character" | "model" | "skin"
        | "topColor" | "bottomColor" => 328,
        _ => 64,
    }
}

/// `advanceStage` in `startup-menu.ts`: move the open picker to
/// its next present stage. `rows` maps field name to choices;
/// `None` means no later stage exists.
pub fn advance_stage(
    dropdown: &BuilderDropdownState,
    rows: &[(String, Vec<CatalogChoice>, String)],
) -> Option<BuilderDropdownState> {
    let chain = stage_chain(&dropdown.field);
    let position = chain.iter().position(|field| *field == dropdown.stage)?;
    for field in chain.iter().skip(position + 1) {
        if let Some((_, choices, value)) = rows.iter().find(|(name, _, _)| name == field) {
            let open = dropdown_open_state(choices, value);
            return Some(BuilderDropdownState {
                field: dropdown.field.clone(),
                stage: field.clone(),
                scroll: open.scroll,
                edition: open.edition,
                collapsed: open.collapsed,
            });
        }
    }
    None
}

/// `retreatStage` in `startup-menu.ts`: move back one stage, or
/// `None` when already at the first stage / no earlier row.
pub fn retreat_stage(
    dropdown: &BuilderDropdownState,
    rows: &[(String, Vec<CatalogChoice>, String)],
) -> Option<BuilderDropdownState> {
    if dropdown.stage == dropdown.field {
        return None;
    }
    let chain = stage_chain(&dropdown.field);
    let position = chain.iter().position(|field| *field == dropdown.stage)?;
    for field in chain.iter().take(position).rev() {
        if let Some((_, choices, value)) = rows.iter().find(|(name, _, _)| name == field) {
            let open = dropdown_open_state(choices, value);
            return Some(BuilderDropdownState {
                field: dropdown.field.clone(),
                stage: field.clone(),
                scroll: open.scroll,
                edition: open.edition,
                collapsed: open.collapsed,
            });
        }
    }
    None
}

/// `builderDropdownSpec` visible window: 8 rows, minus the
/// edition row and the staged back row when present.
pub fn builder_visible_window(has_edition: bool, staged: bool) -> i64 {
    (if has_edition { 7 } else { 8 }) - (if staged { 1 } else { 0 })
}

/// `builderDropdownSpec` items top (`138` no edition, `164` with).
pub fn builder_items_top(has_edition: bool) -> i64 {
    if has_edition {
        164
    } else {
        138
    }
}

/// One dropdown item rect (pitch 27, staged rows shift down one).
pub fn builder_item_rect(panel_x: i64, items_top: i64, index: i64, staged: bool) -> MenuRect {
    MenuRect {
        x: panel_x,
        y: items_top + (index + (if staged { 1 } else { 0 })) * 27,
        width: 248,
        height: 26,
    }
}

/// Edition toggle rects (`switchEdition` controls at y 136).
pub fn builder_toggle_rect(panel_x: i64, rerelease: bool) -> MenuRect {
    MenuRect {
        x: panel_x + (if rerelease { 128 } else { 0 }),
        y: 136,
        width: 120,
        height: 22,
    }
}

/// Page-down/up + wheel scroll steps (`prepareBuilderDropdownScroll`
/// call sites): clamp into `[0, total - visible]`, step one row
/// per wheel notch and one window per page key.
pub fn builder_scroll_step(current: i64, total: i64, visible: i64, page_delta: i64) -> i64 {
    clamp_scroll(current + page_delta, total, visible)
}

/// Wheel step for the open dropdown (`delta_y < 0` advances).
pub fn builder_wheel_scroll(current: i64, total: i64, visible: i64, delta_y: i64) -> i64 {
    builder_scroll_step(current, total, visible, if delta_y < 0 { 1 } else { -1 })
}

// ---------------------------------------------------------------------------
// Server browser menus (`browserControls`/`browserOptionsControls`/
// `browserDetailsControls`): protocol/sort choices, entry labels,
// filter/favorites labels, and detail paging. Row queries and
// actions stay with the host browser (`app_server_browser_live`).
// ---------------------------------------------------------------------------

/// `Game` choice ids in `browserControls`.
pub const BROWSER_PROTOCOL_CHOICES: [(&str, &str); 4] = [
    ("q1", "Quake"),
    ("qw", "QuakeWorld"),
    ("q2", "Quake II"),
    ("q3", "Quake III Arena"),
];

/// Accepted `Game` ids (others are ignored on select).
pub fn browser_protocol_valid(id: &str) -> bool {
    matches!(id, "q1" | "qw" | "q2" | "q3")
}

/// Browser list window (3 rows per page) /
/// details window (8 lines per page).
pub fn browser_pages(row_count: usize, per_page: i64) -> i64 {
    if per_page <= 0 {
        return 1;
    }
    ((row_count as i64 + per_page - 1) / per_page).max(1)
}

/// Entry label: `* name|address  players/max  pingms`
/// (unavailable `?`, blank ping when unknown).
pub fn browser_entry_label(
    is_favorite: bool,
    name_or_address: &str,
    players: Option<i64>,
    max_players: Option<i64>,
    ping_ms: Option<i64>,
) -> String {
    let star = if is_favorite { "* " } else { "" };
    let count = match (players, max_players) {
        (Some(players), Some(max_players)) => format!("{players}/{max_players}"),
        _ => "?".to_string(),
    };
    let ping = ping_ms.map(|ping| format!("{ping}ms")).unwrap_or_default();
    format!("{star}{name_or_address}  {count}  {ping}")
}

/// `Sort/filter` button label.
pub fn browser_filters_label(hide_empty: bool, hide_full: bool) -> &'static str {
    if hide_empty || hide_full {
        "Filters on"
    } else {
        "Sort/filter"
    }
}

/// `Page n/m` button label (browser + details).
pub fn page_label(page: i64, pages: i64) -> String {
    format!("Page {}/{}", page + 1, pages.max(1))
}

/// Favorites toggle label.
pub fn favorites_label(only_favorites: bool) -> &'static str {
    if only_favorites {
        "Favorites only"
    } else {
        "All servers"
    }
}

/// Wrap one details line at 64 chars (`browserDetailsControls`).
pub fn detail_line_chunks(line: &str) -> Vec<String> {
    if line.chars().count() <= 64 {
        return vec![line.to_string()];
    }
    line.chars()
        .collect::<Vec<char>>()
        .chunks(64)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect()
}

/// Wrap every details line, then page at 8.
pub fn browser_detail_lines(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| detail_line_chunks(line))
        .collect()
}

/// Details `Page` button always renders, even for one page.
pub fn browser_detail_page_label(page: i64, line_count: usize) -> String {
    page_label(page, browser_pages(line_count, 8))
}

/// Browser entry rect (pitch 34 from y 252).
pub fn browser_entry_rect(index: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y: 252 + index * 34,
        width: 512,
        height: 30,
    }
}

/// Browser text-entry rect (`text` helper: height 30).
pub fn browser_text_rect(y: i64, width: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y,
        width,
        height: 30,
    }
}

/// Browser button rect (`button` helper: height 30).
pub fn browser_button_rect(x: i64, y: i64, width: i64) -> MenuRect {
    MenuRect {
        x,
        y,
        width,
        height: 30,
    }
}

// ---------------------------------------------------------------------------
// Sound / select / roster menus (`register(soundMenu)`/
// `register(selectMenu)`/`register(rosterMenu)`/`row()`/
// `selectionRow()`/`prepareChoicePage()`): scroll windows,
// choice identity and enable gates. `model.select` calls and the
// controller stay host-bound.
// ---------------------------------------------------------------------------

/// Sound-menu rows (`rows(["environment", "doppler"])`).
pub const SOUND_BASE_ROWS: [&str; 2] = ["environment", "doppler"];

/// Sound binding rect (pitch 36 from y 114, 496 wide).
pub fn sound_binding_rect(index: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y: 114 + index * 36,
        width: 496,
        height: 32,
    }
}

/// Sound scroll content height (36 per control).
pub fn sound_content_height(control_count: i64) -> i64 {
    control_count * 36
}

/// Select scroll content height (33 per choice).
pub fn select_content_height(choice_count: i64) -> i64 {
    choice_count * 33
}

/// Roster scroll content height (33 per row).
pub fn roster_content_height(row_count: i64) -> i64 {
    row_count * 33
}

/// Select button id for one choice.
pub fn choice_button_id(choice_id: &str) -> String {
    format!("ui:startup:choice:{choice_id}")
}

/// Select label (`> ` marks the current value, suffix when
/// unavailable; truncation stays with the host `fit`).
pub fn choice_button_label(is_selected: bool, label: &str, unavailable: Option<&str>) -> String {
    format!(
        "{}{label}{}",
        if is_selected { "> " } else { "" },
        if unavailable.is_some() {
            " (unavailable)"
        } else {
            ""
        }
    )
}

/// Select buttons need an available choice and an idle menu.
pub fn choice_enabled(unavailable: Option<&str>, busy: bool) -> bool {
    unavailable.is_none() && !busy
}

/// `monster:{classname|default}` button id.
pub fn monster_button_id(classname: Option<&str>) -> String {
    format!("ui:startup:monster:{}", classname.unwrap_or("default"))
}

/// `openRoster` status while the roster prepares.
pub const READING_ROSTER_STATUS: &str = "Reading this map's monster roster...";

/// Roster helper text drawn under the rows (`draw`).
pub const ROSTER_HELPER_TEXT: &str = "Map counts shown. * Custom override.";

/// Roster row rect (pitch 33 from y 114).
pub fn roster_row_rect(index: i64) -> MenuRect {
    MenuRect {
        x: 64,
        y: 114 + index * 33,
        width: 512,
        height: 29,
    }
}

/// Monster-source button rect (above the rows).
pub fn roster_source_rect() -> MenuRect {
    MenuRect {
        x: 64,
        y: 78,
        width: 512,
        height: 26,
    }
}

/// `openRoster` gate: custom enemies choice opens the roster.
pub fn opens_roster(field: &str, choice_id: &str, monster_none: bool) -> bool {
    monster_none && field == "enemies" && choice_id == "custom"
}

/// `safeRows`: a throwing `model.rows()` reads as empty.
pub fn safe_rows(result: Result<Vec<SelectionRow>, String>) -> Vec<SelectionRow> {
    result.unwrap_or_default()
}

/// Rows for `fields`, in order, skipping missing fields (`rows`).
pub fn pick_rows<'a>(rows: &'a [SelectionRow], fields: &[&str]) -> Vec<&'a SelectionRow> {
    fields
        .iter()
        .filter_map(|field| rows.iter().find(|row| row.field.name() == *field))
        .collect()
}

/// `selectionRow`: the focused row for monster or field routing.
/// Class roster rows are host-side (`monsterRosterRows`), so the
/// class arm finds nothing here; field routing reads `rows`.
pub fn selection_row<'a>(
    monster_field: &MonsterField,
    field: &str,
    rows: &'a [SelectionRow],
    monster_source: Option<&'a SelectionRow>,
) -> Option<&'a SelectionRow> {
    match monster_field {
        MonsterField::Source => monster_source,
        MonsterField::Class(_) => None,
        MonsterField::None => rows.iter().find(|row| row.field.name() == field),
    }
}

/// `prepareChoicePage` gate: map fields with no monster routing
/// need the map-rules preparation window.
pub fn needs_map_preparation(field: &str, monster_none: bool) -> bool {
    monster_none && field == "map"
}

// ---------------------------------------------------------------------------
// `row()` sound-menu kind: grapple/grenades are special, every
// other row is a picker button.
// ---------------------------------------------------------------------------

/// One `row()` control kind (`choice` / `toggle` / `button`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundRowKind {
    GrappleChoice,
    GrenadesToggle,
    FieldButton,
}

/// `row()` kind dispatch by field name.
pub fn sound_row_kind(field: &str) -> SoundRowKind {
    match field {
        "grapple" => SoundRowKind::GrappleChoice,
        "grenades" => SoundRowKind::GrenadesToggle,
        _ => SoundRowKind::FieldButton,
    }
}

/// Grenades toggle enable gate: enabled only when the draft is
/// on or the enabled choice is available.
pub fn grenades_enabled(value: &str, choices: &[SelectionChoice], busy: bool) -> bool {
    !busy
        && (value == "enabled"
            || choices
                .iter()
                .any(|choice| choice.id == "enabled" && choice.unavailable.is_none()))
}

/// Grenades toggle checked state.
pub fn grenades_checked(value: &str) -> bool {
    value == "enabled"
}

/// Field-button label (`{label}: {selected}`, before `fit`).
pub fn field_button_label(row_label: &str, selected_label: &str) -> String {
    format!("{row_label}: {selected_label}")
}

// ---------------------------------------------------------------------------
// Input routing (`input`): busy guard, session-dropdown escape /
// preview-arm / page+wheel scroll, load wheel paging, main
// escape swallow. Controller dispatch stays host-side.
// ---------------------------------------------------------------------------

/// Keys that arm the builder preview focus (Tab, arrows,
/// PageUp/Down, Home/End).
pub fn arms_preview_focus(code: u32) -> bool {
    matches!(
        code,
        crate::ui_controller::KC_TAB
            | crate::ui_controller::KC_UP
            | crate::ui_controller::KC_DOWN
            | crate::ui_controller::KC_LEFT
            | crate::ui_controller::KC_RIGHT
            | crate::ui_controller::KC_PAGE_UP
            | crate::ui_controller::KC_PAGE_DOWN
            | crate::ui_controller::KC_HOME
            | crate::ui_controller::KC_END
    )
}

/// Session-dropdown input: Escape retreats/closes, page keys
/// page a window, wheel steps one row. Returns the action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionInput {
    None,
    RetreatOrClose,
    PageScroll(i64),
    WheelScroll(i64),
}

/// Page-key direction (`visible` rows per press; multiply by
/// the window via `builder_scroll_step`).
pub fn session_page_keys(code: u32) -> Option<i64> {
    match code {
        crate::ui_controller::KC_PAGE_DOWN => Some(1),
        crate::ui_controller::KC_PAGE_UP => Some(-1),
        _ => None,
    }
}

/// `input` busy gate: everything is consumed while busy.
pub fn busy_consumes_input(busy: bool) -> bool {
    busy
}

/// Main-menu Escape is swallowed (no menu pop).
pub fn main_escape_swallowed(active_is_main: bool, code: u32) -> bool {
    active_is_main && code == crate::ui_controller::KC_ESCAPE
}

/// Caption gating (`captionCommands`): disabled typeface draws
/// nothing.
pub fn captions_enabled(captions_flag: bool) -> bool {
    captions_flag
}

/// Caption safe-region inset (`captionCommands` area).
pub fn caption_area(safe_x: f64, safe_y: f64, safe_w: f64, safe_h: f64) -> (f64, f64, f64, f64) {
    (
        safe_x + 8.0,
        safe_y + safe_h * 0.65,
        safe_w - 16.0,
        safe_h * 0.3,
    )
}

/// Caption text scale (`textScale * min(w/640, h/480)`).
pub fn caption_scale(area_w: f64, area_h: f64, text_scale: f64) -> f64 {
    text_scale * (area_w / 640.0).min(area_h / 480.0)
}

// ---------------------------------------------------------------------------
// Draw extras (`draw`): full title chain with the bound gyro
// menu, and the browser status line. Host rendering stays
// host-side; these are the strings it draws.
// ---------------------------------------------------------------------------

/// Full `draw` title chain including the bound gyro menu.
/// `draw_title` stays the compatibility entry for hosts that do
/// not bind gyro.
pub fn draw_title_with_gyro(
    active: &str,
    gyro_menu: Option<&str>,
    select_label: Option<&str>,
    family: &str,
) -> String {
    if gyro_menu.is_some_and(|gyro| active == gyro) {
        return "Gyro controls".to_string();
    }
    draw_title(active, select_label, family)
}

/// Browser status line: empty text with no rows, the status
/// alone without a selection, `map — status` otherwise.
pub fn browser_status_line(
    has_rows: bool,
    selected_map: Option<&str>,
    status: &str,
) -> Option<String> {
    if !has_rows {
        return None;
    }
    match selected_map {
        Some(map) => Some(format!("{map} — {status}")),
        None => Some(status.to_string()),
    }
}

/// Binding subtitle (`Player 1 - {title}`, before `fit`).
pub fn binding_subtitle(product_title: &str) -> String {
    format!("Player 1 - {product_title}")
}

// ---------------------------------------------------------------------------
// Text measure / fit (`fit`/`fitScale`/`measure` in `startup-menu.ts`):
// truncation to a pixel width over the host text measure. The
// measure itself stays host-side (font atlas); these are the two
// pure search algorithms the labels run through it.
// ---------------------------------------------------------------------------

/// `fit` in `startup-menu.ts`: the text unchanged when it fits,
/// otherwise the longest prefix plus `...` that fits. Slicing is by
/// character (TS slices by UTF-16 unit).
pub fn fit_text(measure: &dyn Fn(&str, f64) -> f64, text: &str, width: f64, scale: f64) -> String {
    if measure(text, scale) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        let candidate: String = chars[..end].iter().collect::<String>() + "...";
        if measure(&candidate, scale) <= width {
            break;
        }
        end -= 1;
    }
    chars[..end].iter().collect::<String>() + "..."
}

/// `fitScale` in `startup-menu.ts`: the largest scale at or below
/// `maximum` that keeps the text inside `width` (12 binary-search
/// steps between 1.2 and `maximum`); the full scale when it fits.
pub fn fit_scale(measure: &dyn Fn(&str, f64) -> f64, text: &str, width: f64, maximum: f64) -> f64 {
    if measure(text, maximum) <= width {
        return maximum;
    }
    let mut low = 1.2f64;
    let mut high = maximum;
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if measure(text, middle) <= width {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

// ---------------------------------------------------------------------------
// Session builder fields (`builderFields` in `startup-menu.ts`):
// the four section tables and the per-row display and enable
// facts of the one-page create-game layout. Row lookup and the
// `valueWidth` measure (`rect.width - measure(label) - 34`) stay
// host-side; the text transforms stay here.
// ---------------------------------------------------------------------------

/// One `builderFields` row spec (field, label, picker flag).
/// `indent` is always unset in the TS table (kept for parity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuilderFieldSpec {
    pub field: &'static str,
    pub label: &'static str,
    pub picker: bool,
    pub indent: bool,
}

/// One `builderFields` section (title, column x, rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuilderSection {
    pub title: &'static str,
    pub x: i64,
    pub fields: &'static [BuilderFieldSpec],
}

/// The section tables of `builderFields` in `startup-menu.ts`.
pub const BUILDER_SECTIONS: &[BuilderSection] = &[
    BuilderSection {
        title: "WORLD",
        x: 64,
        fields: &[
            BuilderFieldSpec {
                field: "product",
                label: "Game",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "mapProduct",
                label: "Map set",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "enemies",
                label: "Monsters",
                picker: true,
                indent: false,
            },
        ],
    },
    BuilderSection {
        title: "PLAYER",
        x: 64,
        fields: &[
            BuilderFieldSpec {
                field: "character",
                label: "Character",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "movement",
                label: "Movement",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "weapons",
                label: "Weapons",
                picker: true,
                indent: false,
            },
        ],
    },
    BuilderSection {
        title: "MATCH",
        x: 328,
        fields: &[
            BuilderFieldSpec {
                field: "seats",
                label: "Players",
                picker: false,
                indent: false,
            },
            BuilderFieldSpec {
                field: "mode",
                label: "Mode",
                picker: false,
                indent: false,
            },
            BuilderFieldSpec {
                field: "rules",
                label: "Rules",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "skill",
                label: "Difficulty",
                picker: false,
                indent: false,
            },
        ],
    },
    BuilderSection {
        title: "KIT",
        x: 328,
        fields: &[
            BuilderFieldSpec {
                field: "grapple",
                label: "Hook",
                picker: false,
                indent: false,
            },
            BuilderFieldSpec {
                field: "grappleStyle",
                label: "Hook style",
                picker: true,
                indent: false,
            },
            BuilderFieldSpec {
                field: "grenades",
                label: "Grenades",
                picker: false,
                indent: false,
            },
        ],
    },
];

/// Builder field rect (indent 14, rows pitch 23 from +15).
pub fn builder_field_rect(section_x: i64, start_y: i64, index: i64, indent: bool) -> MenuRect {
    let shift = if indent { 14 } else { 0 };
    MenuRect {
        x: section_x + shift,
        y: start_y + 15 + index * 23,
        width: 248 - shift,
        height: 22,
    }
}

/// Column cursor start (`cursorByColumn.get(x) ?? 110`).
pub fn builder_section_start_y(previous: Option<i64>) -> i64 {
    previous.unwrap_or(110)
}

/// Column cursor advance (`startY + 15 + present * 23 + 8`).
pub fn builder_section_end_y(start_y: i64, present_count: usize) -> i64 {
    start_y + 15 + present_count as i64 * 23 + 8
}

/// Picker display text: `enemies` drops ` authored monsters`,
/// `weapons` drops a trailing ` weapons`, and staged pickers
/// summarize their deeper stage (`{display} / {staged}`).
pub fn builder_picker_display(
    field: &str,
    selected_label: &str,
    staged_label: Option<&str>,
) -> String {
    let display = match field {
        "enemies" => selected_label.replacen(" authored monsters", "", 1),
        "weapons" => selected_label
            .strip_suffix(" weapons")
            .unwrap_or(selected_label)
            .to_string(),
        _ => selected_label.to_string(),
    };
    match staged_label {
        Some(staged) => format!("{display} / {staged}"),
        None => display,
    }
}

/// Staged-summary source label: `mapProduct` summarizes the `map`
/// stage (dropping `maps/` and `.bsp`); `character` summarizes
/// `model`; every other field has no staged summary.
pub fn builder_staged_label(field: &str, staged_raw: Option<&str>) -> Option<String> {
    let raw = staged_raw?;
    match field {
        "mapProduct" => Some(
            raw.strip_prefix("maps/")
                .unwrap_or(raw)
                .strip_suffix(".bsp")
                .unwrap_or(raw.strip_prefix("maps/").unwrap_or(raw))
                .to_string(),
        ),
        "character" => Some(raw.to_string()),
        _ => None,
    }
}

/// Inline (non-picker) display text: grenades reads `On`/`Off`,
/// everything else the selected choice label.
pub fn builder_inline_display(field: &str, value: &str, selected_label: &str) -> String {
    if field == "grenades" {
        if value == "enabled" {
            "On".to_string()
        } else {
            "Off".to_string()
        }
    } else {
        selected_label.to_string()
    }
}

/// Inline-row enable gate: idle menu, no open dropdown, and —
/// for grenades — the draft is on or the enabled choice is
/// available. `available` holds the ids of available choices.
pub fn builder_inline_enabled(
    field: &str,
    value: &str,
    available: &[&str],
    busy: bool,
    dropdown_open: bool,
) -> bool {
    if busy || dropdown_open {
        return false;
    }
    if field == "grenades" {
        value == "enabled" || available.contains(&"enabled")
    } else {
        true
    }
}

/// Picker value suffix shown on the closed builder row.
pub const BUILDER_PICKER_SUFFIX: &str = " >";

/// Status while map rules load (`prepareChoicePage`).
pub const CHECKING_MAP_RULES_STATUS: &str = "Checking map rules...";

/// Apply a failed async preparation (`openRoster`,
/// `prepareChoicePage`, arena load): the status shows the error
/// and the menu idles again.
pub fn preparation_failed(state: &mut StartupMenuState, error: &str) {
    state.set_status(error, false);
}

// ---------------------------------------------------------------------------
// Session builder footer (`builderFooter` in `startup-menu.ts`):
// the network/mods/browse/lobby row, then Back and Play (or Start
// server). The activations (copying the hosting draft, opening
// the browser/lobby) stay host-side; the widths and labels
// are the contract.
// ---------------------------------------------------------------------------

/// One builder footer entry (control id without the prefix).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuilderFooterEntry {
    pub id: &'static str,
    pub label: String,
    pub rect: MenuRect,
}

/// Footer entry widths (hosting is the flex entry, width 0).
pub const BUILDER_FOOTER_MODS_WIDTH: i64 = 72;
pub const BUILDER_FOOTER_BROWSE_WIDTH: i64 = 118;
pub const BUILDER_FOOTER_LOBBY_WIDTH: i64 = 102;
/// Footer row geometry.
pub const BUILDER_FOOTER_Y: i64 = 388;
pub const BUILDER_FOOTER_HEIGHT: i64 = 24;
pub const BUILDER_FOOTER_GAP: i64 = 8;
pub const BUILDER_FOOTER_WIDTH: i64 = 512;
pub const BUILDER_FOOTER_X: i64 = 64;

/// Hosting footer label (`Network: local only` offline, else
/// `Network: hosting`).
pub fn builder_hosting_label(kind: &str) -> &'static str {
    if kind == "offline" {
        "Network: local only"
    } else {
        "Network: hosting"
    }
}

/// Play footer label (`Play` offline, `Start server` hosting).
pub fn builder_play_label(kind: &str) -> &'static str {
    if kind == "offline" {
        "Play"
    } else {
        "Start server"
    }
}

/// Footer entries in order: hosting (flex), mods (when bound),
/// browse (when a browser exists), lobby (when bound), then Back
/// and Play. The control `enabled` adds the footer gate (idle,
/// no open dropdown) on top of the busy gate.
pub fn builder_footer_layout(
    has_mods: bool,
    has_browser: bool,
    has_lobby: bool,
    hosting_kind: &str,
) -> Vec<BuilderFooterEntry> {
    let mut widths: Vec<(BuilderFooterEntry, i64)> = Vec::new();
    let mut x = BUILDER_FOOTER_X;
    let mut spec: Vec<(&'static str, String, i64)> = vec![(
        "hosting",
        builder_hosting_label(hosting_kind).to_string(),
        0,
    )];
    if has_mods {
        spec.push(("mods", "Mods".to_string(), BUILDER_FOOTER_MODS_WIDTH));
    }
    if has_browser {
        spec.push((
            "browse",
            "Find servers".to_string(),
            BUILDER_FOOTER_BROWSE_WIDTH,
        ));
    }
    if has_lobby {
        spec.push((
            "local-lobby",
            "Local lobby".to_string(),
            BUILDER_FOOTER_LOBBY_WIDTH,
        ));
    }
    let fixed: i64 = spec.iter().map(|(_, _, width)| width).sum();
    let gaps = (spec.len() as i64 - 1).max(0) * BUILDER_FOOTER_GAP;
    for (id, label, width) in spec {
        let resolved = if width == 0 {
            BUILDER_FOOTER_WIDTH - fixed - gaps
        } else {
            width
        };
        let rect = MenuRect {
            x,
            y: BUILDER_FOOTER_Y,
            width: resolved,
            height: BUILDER_FOOTER_HEIGHT,
        };
        widths.push((BuilderFooterEntry { id, label, rect }, resolved));
        x += resolved + BUILDER_FOOTER_GAP;
    }
    let mut entries: Vec<BuilderFooterEntry> = widths.into_iter().map(|(entry, _)| entry).collect();
    entries.push(BuilderFooterEntry {
        id: "back",
        label: "Back".to_string(),
        rect: MenuRect {
            x: 64,
            y: 416,
            width: 248,
            height: 26,
        },
    });
    entries.push(BuilderFooterEntry {
        id: "play",
        label: builder_play_label(hosting_kind).to_string(),
        rect: MenuRect {
            x: 328,
            y: 416,
            width: 248,
            height: 26,
        },
    });
    entries
}

/// Footer enable gate (`footerEnabled = dropdown === null`).
pub fn builder_footer_enabled(dropdown_open: bool) -> bool {
    !dropdown_open
}

// ---------------------------------------------------------------------------
// Dropdown spec items (`builderDropdownSpec` in `startup-menu.ts`):
// unified item scale, group/choice labels and control ids, the
// unavailable-edition fallback, and the staged back row. The
// `count` the window slices is [`builder_visible_window`].
// ---------------------------------------------------------------------------

/// Dropdown item text width the scale search fits (`fitScale`).
pub const BUILDER_DROPDOWN_ITEM_WIDTH: f64 = 216.0;

/// Unified item scale: the minimum `fitScale` over every entry
/// label at the field scale.
pub fn builder_dropdown_item_scale(measure: &dyn Fn(&str, f64) -> f64, labels: &[String]) -> f64 {
    let maximum = crate::menu_theme::MENU_TEXT.field;
    labels.iter().fold(maximum, |scale, label| {
        scale.min(fit_scale(
            measure,
            label,
            BUILDER_DROPDOWN_ITEM_WIDTH,
            maximum,
        ))
    })
}

/// Group header label (`- ` expanded, `+ ` collapsed).
pub fn builder_header_label(expanded: bool, group: &str) -> String {
    format!("{}{group}", if expanded { "- " } else { "+ " })
}

/// Group header control id.
pub fn builder_group_control_id(group: &str) -> String {
    format!("ui:startup:group:{group}")
}

/// Choice item label (`> ` marks the current variant).
pub fn builder_choice_label(selected: bool, label: &str) -> String {
    format!("{}{label}", if selected { "> " } else { "" })
}

/// Choice control id: the selected appearance row reuses the
/// field id, everything else gets a choice id.
pub fn builder_choice_control_id(
    appearance: bool,
    selected: bool,
    row_id: &str,
    choice_id: &str,
) -> String {
    if appearance || !selected {
        format!("ui:startup:choice:{choice_id}")
    } else {
        format!("ui:startup:{row_id}")
    }
}

/// Staged back-row label (`< {previous}`).
pub fn builder_stage_back_label(previous_label: &str) -> String {
    format!("< {previous_label}")
}

/// Staged back-row control id.
pub const BUILDER_STAGE_BACK_ID: &str = "ui:startup:stage-back";

/// Unavailable-edition fallback: when the preferred variant is
/// unavailable, the first available variant of the same title
/// serves instead; otherwise the choice itself.
pub fn builder_fallback_choice<'a>(
    choices: &'a [CatalogChoice],
    choice: &'a CatalogChoice,
) -> &'a CatalogChoice {
    if choice.unavailable.is_none() {
        return choice;
    }
    let key = variant_key(choice);
    choices
        .iter()
        .find(|candidate| variant_key(candidate) == key && candidate.unavailable.is_none())
        .unwrap_or(choice)
}

/// Selected-variant test (same title, either edition).
pub fn builder_choice_selected(current: Option<&CatalogChoice>, choice: &CatalogChoice) -> bool {
    current.is_some_and(|picked| variant_key(picked) == variant_key(choice))
}

/// Edition-counterpart id for `switchEdition`: the counterpart
/// of the current pick in the other edition, when it is a
/// different id and installed; otherwise `None`.
pub fn builder_edition_counterpart(
    choices: &[CatalogChoice],
    current_id: &str,
    edition: &str,
) -> Option<String> {
    let current = choices.iter().find(|choice| choice.id == current_id)?;
    if current.edition.as_deref() == Some(edition) {
        return None;
    }
    let counterpart = edition_variant(choices, current, edition)?;
    if counterpart.id != current.id && counterpart.unavailable.is_none() {
        Some(counterpart.id.clone())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Character viewer (`builderViewer` in `startup-menu.ts`): the
// hover/keyboard-focus preview candidate, the per-stage override
// mapping, and the family-specific caption. The turntable itself
// and the preview state stay host-side.
// ---------------------------------------------------------------------------

/// Preview overrides for the open appearance stage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuilderPreviewOverrides {
    pub character: Option<String>,
    pub model: Option<String>,
    pub skin: Option<String>,
    pub top_color: Option<String>,
    pub bottom_color: Option<String>,
}

/// Preview candidate index: the hovered row wins; otherwise the
/// focused row counts only when the preview focus is armed,
/// the focus is not on the first candidate, or the focused row
/// is the selected one (`builderPreviewFocusArmed`).
/// Candidates are `0`-indexed over the available non-header rows.
pub fn builder_preview_candidate(
    hovered: Option<usize>,
    focused: Option<usize>,
    armed: bool,
    focused_is_selected: bool,
) -> Option<usize> {
    hovered.or_else(|| focused.filter(|index| armed || *index != 0 || focused_is_selected))
}

/// Map the candidate to the override for the open stage
/// (character/model/skin/topColor/bottomColor).
pub fn builder_preview_overrides(stage: &str, candidate: Option<&str>) -> BuilderPreviewOverrides {
    let mut overrides = BuilderPreviewOverrides::default();
    let Some(id) = candidate else {
        return overrides;
    };
    match stage {
        "character" => overrides.character = Some(id.to_string()),
        "model" => overrides.model = Some(id.to_string()),
        "skin" => overrides.skin = Some(id.to_string()),
        "topColor" => overrides.top_color = Some(id.to_string()),
        "bottomColor" => overrides.bottom_color = Some(id.to_string()),
        _ => {}
    }
    overrides
}

/// Color label for a preview value (choice label by string id).
pub fn builder_color_label(value: i64, choices: &[CatalogChoice]) -> String {
    let id = value.to_string();
    choices
        .iter()
        .find(|choice| choice.id == id)
        .map(|choice| choice.label.clone())
        .unwrap_or(id)
}

/// Viewer caption: Q1 lists both colors, other families the skin.
pub fn builder_viewer_label(
    family: &str,
    model: &str,
    skin: &str,
    top_label: &str,
    bottom_label: &str,
) -> String {
    if family == "q1" {
        let model_label = if model == "player" {
            "Quake player"
        } else {
            model
        };
        format!("{model_label} · {top_label} / {bottom_label}")
    } else {
        format!(
            "{model} · {}",
            if skin.is_empty() { "Default" } else { skin }
        )
    }
}

/// Viewer panel and image rects.
pub fn builder_viewer_panel() -> MenuRect {
    MenuRect {
        x: 320,
        y: 110,
        width: 264,
        height: 272,
    }
}

/// Viewer image rect.
pub fn builder_viewer_rect() -> MenuRect {
    MenuRect {
        x: 368,
        y: 118,
        width: 168,
        height: 224,
    }
}

/// Viewer `Done` control rect.
pub fn builder_done_rect() -> MenuRect {
    MenuRect {
        x: 328,
        y: 358,
        width: 248,
        height: 20,
    }
}

// ---------------------------------------------------------------------------
// Builder state transitions (`StartupMenu` in `startup-menu.ts`):
// the state writes behind picker-open, group toggle, edition
// switch, scroll, stage advance/retreat, and the Escape key.
// Row lookups and `model.select` writes stay host-side.
// ---------------------------------------------------------------------------

/// Map-stage scroll needs the map-rules preparation
/// (`prepareBuilderDropdownScroll`).
pub fn builder_stage_needs_map_preparation(stage: &str) -> bool {
    stage == "map"
}

/// Session-dropdown window for paging/wheel (`visible`, edition
/// sizes as in `input`).
pub fn session_visible(has_edition: bool) -> i64 {
    if has_edition {
        7
    } else {
        8
    }
}

/// Page-key step for the open dropdown (one window per press).
pub fn session_page_scroll(current: i64, total: i64, has_edition: bool, page_down: bool) -> i64 {
    builder_scroll_step(
        current,
        total,
        session_visible(has_edition),
        if page_down {
            session_visible(has_edition)
        } else {
            -session_visible(has_edition)
        },
    )
}

/// Wheel step for the open dropdown (one row per notch).
pub fn session_wheel_scroll(current: i64, total: i64, has_edition: bool, delta_y: i64) -> i64 {
    builder_wheel_scroll(current, total, session_visible(has_edition), delta_y)
}

/// Roster-row class match (`selectionRow` class arm): the
/// index of the roster row for `classname`, if any.
pub fn roster_row_index(classnames: &[Option<String>], classname: Option<&str>) -> Option<usize> {
    classnames
        .iter()
        .position(|name| name.as_deref() == classname)
}

impl StartupMenuState {
    /// Picker row activation: open the dropdown at its field and
    /// disarm the preview focus.
    pub fn open_builder_dropdown(&mut self, field: &str, choices: &[CatalogChoice], value: &str) {
        let open = dropdown_open_state(choices, value);
        self.builder_dropdown = Some(BuilderDropdownState {
            field: field.to_string(),
            stage: field.to_string(),
            scroll: open.scroll,
            edition: open.edition,
            collapsed: open.collapsed,
        });
        self.builder_preview_focus_armed = false;
    }

    /// Close the open dropdown and disarm the preview focus.
    pub fn close_builder_dropdown(&mut self) {
        self.builder_dropdown = None;
        self.builder_preview_focus_armed = false;
    }

    /// Group header toggle: collapse an expanded group or
    /// expand a collapsed one.
    pub fn toggle_builder_group(&mut self, group: &str) {
        if let Some(dropdown) = &mut self.builder_dropdown {
            if dropdown.collapsed.contains(&group.to_string()) {
                dropdown.collapsed.retain(|name| name != group);
            } else {
                dropdown.collapsed.push(group.to_string());
            }
        }
    }

    /// Edition toggle: store the edition and restart the scroll.
    /// The counterpart `model.select` stays host-side (see
    /// [`builder_edition_counterpart`]).
    pub fn switch_builder_edition(&mut self, edition: &str) {
        if let Some(dropdown) = &mut self.builder_dropdown {
            dropdown.edition = Some(edition.to_string());
            dropdown.scroll = 0;
        }
    }

    /// Scroll the open dropdown (clamped); returns true when the
    /// map stage needs its rules preparation.
    pub fn scroll_builder_dropdown(&mut self, scroll: i64, total: i64, visible: i64) -> bool {
        let Some(dropdown) = &mut self.builder_dropdown else {
            return false;
        };
        dropdown.scroll = clamp_scroll(scroll, total, visible);
        builder_stage_needs_map_preparation(&dropdown.stage)
    }

    /// Choice activation close gate: close after the final
    /// stage unless the appearance preview stays for a fresh
    /// (non-selected) re-pick.
    pub fn builder_closes_after_pick(appearance: bool, was_selected: bool, advanced: bool) -> bool {
        !(advanced || (appearance && !was_selected))
    }

    /// Escape on the session dropdown: retreat one stage, or
    /// close when already at the first stage. Returns true when
    /// the key was consumed.
    pub fn escape_builder_dropdown(
        &mut self,
        rows: &[(String, Vec<CatalogChoice>, String)],
    ) -> bool {
        let Some(dropdown) = &self.builder_dropdown else {
            return false;
        };
        if let Some(next) = retreat_stage(dropdown, rows) {
            self.builder_dropdown = Some(next);
        } else {
            self.close_builder_dropdown();
        }
        true
    }

    /// Stage advance (`advanceStage`): move to the next present
    /// stage. Returns true on move.
    pub fn advance_builder_stage(&mut self, rows: &[(String, Vec<CatalogChoice>, String)]) -> bool {
        let Some(dropdown) = &self.builder_dropdown else {
            return false;
        };
        let Some(next) = advance_stage(dropdown, rows) else {
            return false;
        };
        self.builder_dropdown = Some(next);
        true
    }

    /// Field-row activation for the sound/select rows (`row`):
    /// route to the field and open the select menu.
    pub fn pick_field_row(&mut self, field: &str) -> &'static str {
        self.monster_field = MonsterField::None;
        self.field = field.to_string();
        STARTUP_SELECT_MENU
    }

    /// Choice page open (`prepareChoicePage`): store the page;
    /// map pages with no monster routing need the rules
    /// preparation window (`page * 7`, 7).
    pub fn prepare_choice_page(&mut self, page: i64) -> Option<(i64, i64)> {
        self.page = page;
        if needs_map_preparation(
            &self.field,
            matches!(self.monster_field, MonsterField::None),
        ) {
            Some(choice_page_window(page))
        } else {
            None
        }
    }

    /// `openRoster` begin: busy status while the roster loads.
    pub fn open_roster_begin(&mut self) {
        self.set_status(READING_ROSTER_STATUS, true);
    }

    /// `openRoster` success: clear the status, open the roster.
    pub fn open_roster_ready(&mut self) -> &'static str {
        self.set_status("", false);
        STARTUP_ROSTER_MENU
    }

    /// Hosting `Apply` settle: success clears the status and
    /// closes; validation failure shows the error instead.
    pub fn apply_hosting(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.status.clear();
                true
            }
            Err(error) => {
                self.set_status(&error, false);
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Draw completion (`draw`/`captionCommands` in `startup-menu.ts`):
// title suppression for foreign menus, caption font/armed facts,
// scroll windows, save detail lines, and hover-unavailable text.
// Command rendering stays host-side.
// ---------------------------------------------------------------------------

/// Foreign-menu prefixes the title guard skips (`draw`): the
/// settings, library, binding, mods, LLM, display, input,
/// accessibility, and local menus draw their own titles.
pub const TITLE_SUPPRESSED_PREFIXES: &[&str] = &[
    "menu:settings:",
    "menu:library:",
    "menu:bindings:",
    "menu:mods:",
    "menu:settings:llm",
    "menu:settings:display:",
    "menu:settings:input:",
    "menu:settings:accessibility:",
    "menu:local:",
];

/// Whether `draw` skips the title text for this active menu.
pub fn suppresses_title(active: &str) -> bool {
    TITLE_SUPPRESSED_PREFIXES
        .iter()
        .any(|prefix| active.starts_with(prefix))
}

/// Caption font: the bold typeface reads the title font.
pub fn caption_uses_title_font(bold: bool) -> bool {
    bold
}

/// `captionCommands` material error.
pub const CAPTION_MATERIAL_ERROR: &str = "Caption text requested a material draw";

/// Sound scroll window.
pub fn sound_scroll_rect() -> MenuRect {
    MenuRect {
        x: 64,
        y: 114,
        width: 512,
        height: 288,
    }
}

/// Select/roster scroll window.
pub fn select_scroll_rect() -> MenuRect {
    MenuRect {
        x: 64,
        y: 114,
        width: 512,
        height: 297,
    }
}

/// Hover-unavailable text for the select menu (`draw`): the
/// focused choice's unavailable reason, when the focus id is a
/// choice id with a reason.
pub fn hover_unavailable_text(
    focused_id: Option<&str>,
    choices: &[CatalogChoice],
) -> Option<String> {
    let focused = focused_id?;
    let choice_id = focused.strip_prefix("ui:startup:choice:")?;
    choices
        .iter()
        .find(|choice| choice.id == choice_id)
        .and_then(|choice| choice.unavailable.clone())
}

/// Save detail line (`draw`: `{game}  -  {stamp}`; the stamp is
/// the host locale string).
pub fn save_detail_label(game: &str, stamp: &str) -> String {
    format!("{game}  -  {stamp}")
}

/// Save hover gate: the unavailable reason shows only while the
/// cursor is over the save row.
pub fn save_unavailable_hover_text(
    unavailable: Option<&str>,
    cursor_inside: bool,
) -> Option<String> {
    if cursor_inside {
        unavailable.map(str::to_string)
    } else {
        None
    }
}

/// Save-list error line (`draw`): only non-null errors draw.
pub fn save_error_text(error: Option<&str>) -> Option<String> {
    error.map(str::to_string)
}

/// Browser status union (`draw` on the browser menu): the empty
/// message with no rows, the status alone without a selection,
/// `map — status` otherwise. [`browser_status_line`] covers the
/// non-empty branches.
pub fn browser_status_union(
    has_rows: bool,
    empty_message: &str,
    selected_map: Option<&str>,
    status: &str,
) -> String {
    if !has_rows {
        return empty_message.to_string();
    }
    match selected_map {
        Some(map) => format!("{map} — {status}"),
        None => status.to_string(),
    }
}

/// Browser list window: entries per page and the clamped page.
pub fn browser_entry_page(page: i64, row_count: usize) -> (i64, usize, i64) {
    let pages = browser_pages(row_count, 3);
    let clamped = page.min(pages - 1).max(0);
    (clamped, (clamped as usize) * 3, 3)
}

/// Browser text-entry bounds (`maximumLength`).
pub const BROWSER_TEXT_MAX_LENGTH: usize = 255;
/// Browser master-address entry bound.
pub const BROWSER_MASTER_MAX_LENGTH: usize = 2048;

/// Browser options row tops (sort, hide-empty, hide-full, master).
pub const BROWSER_OPTIONS_ROWS: [i64; 4] = [118, 152, 186, 226];
/// Browser main rows: protocol, address text, query row, filter
/// text, and the paging/connect row tops.
pub const BROWSER_MAIN_ROWS: [i64; 5] = [108, 144, 180, 216, 358];
/// Browser connect/details/back row top.
pub const BROWSER_CONNECT_ROW: i64 = 396;
