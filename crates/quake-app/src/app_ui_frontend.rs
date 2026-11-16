// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup frontend selection draft.
//! Port of the draft/state-machine half of
//! `src/app/bootstrap/startup-selection.ts` (`StartupSelectionField`,
//! `StartupSelectionChoice`, `StartupSelectionRow`, `StartupHosting`,
//! `StartupSelectionModel` values/select/setDisplay/options/summary)
//! plus the menu id table of `src/app/bootstrap/startup-menu.ts`.
//!
//! The catalog (installed products, maps, models, skins, match-mode
//! availability) stays behind [`SelectionCatalog`]: the host supplies the
//! choice tables and this module owns the live selection state, its cascade
//! rules, hosting port derivation, and the validated launch-options
//! projection over [`crate::app_options::ApplicationOptions`].
//!
//! NEEDS-LIB-REGISTRATION: pub mod app_ui_frontend; in crates/quake-app/src/lib.rs

use std::collections::HashMap;

use quake_contracts::content::GameFamily;

use crate::app_options::{ApplicationOptions, ExplicitRules, GameMode, MatchRules};

/// Resolved launch (`StartupLaunch` in `startup-selection.ts`):
/// validated options + executable recipe projection.
#[derive(Clone, Debug)]
pub struct StartupLaunch {
    pub options: ApplicationOptions,
    pub recipe: quake_contracts::content::ExecutableRecipe,
}

// ---------------------------------------------------------------------------
// Menu ids (startup-menu.ts)
// ---------------------------------------------------------------------------

/// Startup main menu.
pub const STARTUP_MAIN_MENU: &str = "menu:startup:main";
/// Startup server-browser menu.
pub const STARTUP_BROWSER_MENU: &str = "menu:startup:servers";
/// Startup server filter menu.
pub const STARTUP_BROWSER_FILTERS_MENU: &str = "menu:startup:server-filters";
/// Startup server-details menu.
pub const STARTUP_BROWSER_DETAILS_MENU: &str = "menu:startup:server-details";
/// Startup native-family menu.
pub const STARTUP_NATIVE_FAMILY_MENU: &str = "menu:startup:native-family";
/// Startup native-campaign menu.
pub const STARTUP_NATIVE_CAMPAIGN_MENU: &str = "menu:startup:native-campaign";
/// Startup native-difficulty menu.
pub const STARTUP_NATIVE_DIFFICULTY_MENU: &str = "menu:startup:native-difficulty";
/// Startup session menu.
pub const STARTUP_SESSION_MENU: &str = "menu:startup:session";
/// Startup hosting menu.
pub const STARTUP_HOSTING_MENU: &str = "menu:startup:hosting";
/// Startup options menu.
pub const STARTUP_OPTIONS_MENU: &str = "menu:startup:options";
/// Startup sound menu.
pub const STARTUP_SOUND_MENU: &str = "menu:startup:sound";
/// Startup selection menu.
pub const STARTUP_SELECT_MENU: &str = "menu:startup:select";
/// Startup roster menu.
pub const STARTUP_ROSTER_MENU: &str = "menu:startup:roster";
/// Startup load menu.
pub const STARTUP_LOAD_MENU: &str = "menu:startup:load";
/// Startup library menu.
pub const STARTUP_LIBRARY_MENU: &str = "menu:startup:library";

// ---------------------------------------------------------------------------
// Selection fields and choices (startup-selection.ts)
// ---------------------------------------------------------------------------

/// `StartupSelectionField` in `startup-selection.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrontendField {
    Doppler,
    Environment,
    Product,
    MapProduct,
    Map,
    Movement,
    Character,
    Model,
    Skin,
    TopColor,
    BottomColor,
    Weapons,
    Enemies,
    Grapple,
    GrappleStyle,
    Grenades,
    Mode,
    Rules,
    Skill,
    Seats,
    Renderer,
}

impl FrontendField {
    pub fn name(self) -> &'static str {
        match self {
            FrontendField::Doppler => "doppler",
            FrontendField::Environment => "environment",
            FrontendField::Product => "product",
            FrontendField::MapProduct => "mapProduct",
            FrontendField::Map => "map",
            FrontendField::Movement => "movement",
            FrontendField::Character => "character",
            FrontendField::Model => "model",
            FrontendField::Skin => "skin",
            FrontendField::TopColor => "topColor",
            FrontendField::BottomColor => "bottomColor",
            FrontendField::Weapons => "weapons",
            FrontendField::Enemies => "enemies",
            FrontendField::Grapple => "grapple",
            FrontendField::GrappleStyle => "grappleStyle",
            FrontendField::Grenades => "grenades",
            FrontendField::Mode => "mode",
            FrontendField::Rules => "rules",
            FrontendField::Skill => "skill",
            FrontendField::Seats => "seats",
            FrontendField::Renderer => "renderer",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().into_iter().find(|field| field.name() == name)
    }

    pub fn all() -> [FrontendField; 21] {
        [
            FrontendField::Doppler,
            FrontendField::Environment,
            FrontendField::Product,
            FrontendField::MapProduct,
            FrontendField::Map,
            FrontendField::Movement,
            FrontendField::Character,
            FrontendField::Model,
            FrontendField::Skin,
            FrontendField::TopColor,
            FrontendField::BottomColor,
            FrontendField::Weapons,
            FrontendField::Enemies,
            FrontendField::Grapple,
            FrontendField::GrappleStyle,
            FrontendField::Grenades,
            FrontendField::Mode,
            FrontendField::Rules,
            FrontendField::Skill,
            FrontendField::Seats,
            FrontendField::Renderer,
        ]
    }
}

/// `StartupSelectionChoice` in `startup-selection.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionChoice {
    pub id: String,
    pub label: String,
    pub unavailable: Option<String>,
}

impl SelectionChoice {
    pub fn available(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            unavailable: None,
        }
    }

    pub fn unavailable(
        id: impl Into<String>,
        label: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            unavailable: Some(reason.into()),
        }
    }
}

/// `StartupSelectionRow` in `startup-selection.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionRow {
    pub field: FrontendField,
    pub label: String,
    pub value: String,
    pub choices: Vec<SelectionChoice>,
}

// ---------------------------------------------------------------------------
// Hosting (startup-selection.ts `hosting` / `setHosting`)
// ---------------------------------------------------------------------------

/// `StartupHosting.kind` in `startup-selection.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostingKind {
    Offline,
    NativeServer,
    UnifiedServer,
}

/// `StartupHosting` in `startup-selection.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hosting {
    pub kind: HostingKind,
    pub port: u32,
    /// Q1 protocol when the product hosts native over the Q1
    /// family (the `q1Protocol` in `StartupHosting`).
    pub q1_protocol: Option<quake_network::q1_discovery::Q1Protocol>,
}

impl Hosting {
    fn offline_default_port(family: GameFamily, q2_kex: bool, quakeworld: bool) -> u32 {
        match family {
            GameFamily::Q3 => 27960,
            GameFamily::Q2 => {
                if q2_kex {
                    5069
                } else {
                    27910
                }
            }
            GameFamily::Q1 => {
                if quakeworld {
                    27500
                } else {
                    26000
                }
            }
        }
    }

    /// Default Q1 protocol for a hosting product (`defaultNetQuakeProfile(15)`
    /// in TS): Q1 non-quakeworld products host native over NetQuake.
    fn default_q1_protocol(family: GameFamily, quakeworld: bool) -> Option<quake_network::q1_discovery::Q1Protocol> {
        if family == GameFamily::Q1 && !quakeworld {
            Some(quake_network::q1_discovery::Q1Protocol::NetQuake)
        } else {
            None
        }
    }

    /// `hosting` in `startup-selection.ts`: native/unified kinds keep the
    /// caller-supplied port; offline derives the family default.
    pub fn offline(family: GameFamily, q2_kex: bool, quakeworld: bool) -> Self {
        Hosting {
            kind: HostingKind::Offline,
            port: Self::offline_default_port(family, q2_kex, quakeworld),
            q1_protocol: Self::default_q1_protocol(family, quakeworld),
        }
    }

    pub fn with_kind(kind: HostingKind, port: u32, family: GameFamily, quakeworld: bool) -> Self {
        Hosting {
            kind,
            port,
            q1_protocol: Self::default_q1_protocol(family, quakeworld),
        }
    }

    /// Validate a `setHosting` payload (`Port must be a whole number from
    /// 1 to 65535`).
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=65535).contains(&self.port) {
            return Err("Port must be a whole number from 1 to 65535".to_string());
        }
        Ok(())
    }

    /// Client-side hosting: q1 products host native over the q1 protocol
    /// unless marked quakeworld; other families host native, or unified
    /// when the network kind says so.
    pub fn for_network(
        kind: HostingKind,
        port: u32,
        family: GameFamily,
        q2_kex: bool,
        quakeworld: bool,
    ) -> Self {
        match kind {
            HostingKind::NativeServer | HostingKind::UnifiedServer => Hosting::with_kind(kind, port, family, quakeworld),
            HostingKind::Offline => Self::offline(family, q2_kex, quakeworld),
        }
    }

    /// Full hosting construction with an explicit Q1 protocol
    /// (`setHosting` in `startup-selection.ts` carries `q1Protocol`
    /// when the product hosts native).
    pub fn with_protocol(
        kind: HostingKind,
        port: u32,
        family: GameFamily,
        quakeworld: bool,
        q1_protocol: Option<quake_network::q1_discovery::Q1Protocol>,
    ) -> Self {
        let default = Self::default_q1_protocol(family, quakeworld);
        Hosting {
            kind,
            port,
            q1_protocol: q1_protocol.or(default),
        }
    }
}

// ---------------------------------------------------------------------------
// Selection catalog (host-supplied choice tables)
// ---------------------------------------------------------------------------

/// Host-supplied choice tables for one select step. The draft owns no
/// catalog state: every `select` validates against these tables exactly as
/// `StartupSelectionModel::select` validates against `rows()`.
pub struct SelectionCatalog<'a> {
    /// Choices for the field being selected.
    pub field_choices: &'a [SelectionChoice],
    /// Available character models (for model/character cascades).
    pub models: &'a [SelectionChoice],
    /// Available character skins (for skin reconciliation).
    pub skins: &'a [SelectionChoice],
    /// Default map for the product/mapProduct after a product change.
    pub default_map: &'a str,
    /// Family of the selected product (enemies reset + hosting ports).
    pub product_family: GameFamily,
    /// Family of the map geometry (enemies q3 native reset).
    pub geometry_family: GameFamily,
    /// Family of the character source (preferred model fallback).
    pub character_family: GameFamily,
    /// `matchModeUnavailable(mode, rules)`: `Some(reason)` when the rules
    /// are unavailable for the mode. The mode/rules cascade resets to
    /// `"standard"` while this reports unavailable.
    pub rules_unavailable: &'a dyn Fn(&str, &str) -> Option<String>,
}

/// No rules are mode-restricted (default for callers without a catalog).
fn no_rules_unavailable(_mode: &str, _rules: &str) -> Option<String> {
    None
}

impl Default for SelectionCatalog<'_> {
    fn default() -> Self {
        Self {
            field_choices: &[],
            models: &[],
            skins: &[],
            default_map: "",
            product_family: GameFamily::Q1,
            geometry_family: GameFamily::Q1,
            character_family: GameFamily::Q1,
            rules_unavailable: &no_rules_unavailable,
        }
    }
}

// ---------------------------------------------------------------------------
// The draft (StartupSelectionModel values/select/setDisplay/options/summary)
// ---------------------------------------------------------------------------

/// Display slice of the draft (`setDisplay` in `startup-selection.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySelection {
    pub width: i64,
    pub height: i64,
    pub gamma: f64,
}

/// Live startup-selection draft: the `values` map plus per-character model
/// memory and display slice from `StartupSelectionModel`. The character
/// family is tracked separately because the `character` value carries a
/// catalog product id (as in TS), not a family name. Hosting resolution
/// (`hosting`/`setHosting` in `startup-selection.ts`) is owned as
/// `hosting`; `build_options` projects it onto `ApplicationOptions.network`.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontendDraft {
    values: HashMap<FrontendField, String>,
    selected_models: HashMap<String, String>,
    display: DisplaySelection,
    display_overrides_consumed: bool,
    character_family: GameFamily,
    hosting: Hosting,
}

impl FrontendDraft {
    /// `StartupSelectionModel` constructor over `ApplicationOptions`.
    pub fn from_options(options: &ApplicationOptions) -> Self {
        let rules = options.rules.unwrap_or_else(|| {
            let product = options.product.as_str();
            if product.ends_with("-ctf") {
                MatchRules::Ctf
            } else if product.ends_with("-lmctf") {
                MatchRules::Lmctf
            } else {
                MatchRules::Standard
            }
        });
        let mut values = HashMap::new();
        let set =
            |field: FrontendField, value: String, values: &mut HashMap<FrontendField, String>| {
                values.insert(field, value);
            };
        set(FrontendField::Product, options.product.clone(), &mut values);
        set(
            FrontendField::MapProduct,
            options
                .map_product
                .clone()
                .unwrap_or_else(|| options.product.clone()),
            &mut values,
        );
        set(FrontendField::Map, options.map.clone(), &mut values);
        set(
            FrontendField::Movement,
            options
                .movement_product
                .clone()
                .unwrap_or_else(|| options.movement.as_str().to_string()),
            &mut values,
        );
        set(
            FrontendField::Character,
            options.character.as_str().to_string(),
            &mut values,
        );
        set(
            FrontendField::Model,
            options.character_model.clone(),
            &mut values,
        );
        set(
            FrontendField::Skin,
            options.character_skin.clone().unwrap_or_default(),
            &mut values,
        );
        set(
            FrontendField::TopColor,
            options.character_top_color.unwrap_or(0).to_string(),
            &mut values,
        );
        set(
            FrontendField::BottomColor,
            options.character_bottom_color.unwrap_or(0).to_string(),
            &mut values,
        );
        set(FrontendField::Doppler, "source".to_string(), &mut values);
        set(
            FrontendField::Environment,
            "audio-content".to_string(),
            &mut values,
        );
        set(FrontendField::Weapons, "native".to_string(), &mut values);
        set(FrontendField::Enemies, "native".to_string(), &mut values);
        set(FrontendField::Grapple, "native".to_string(), &mut values);
        set(
            FrontendField::GrappleStyle,
            "native".to_string(),
            &mut values,
        );
        set(FrontendField::Grenades, "native".to_string(), &mut values);
        set(
            FrontendField::Mode,
            options.mode.as_str().to_string(),
            &mut values,
        );
        set(
            FrontendField::Rules,
            rules.as_str().to_string(),
            &mut values,
        );
        set(FrontendField::Skill, options.skill.to_string(), &mut values);
        set(FrontendField::Seats, options.seats.to_string(), &mut values);
        set(
            FrontendField::Renderer,
            options.renderer.as_str().to_string(),
            &mut values,
        );
        let mut selected_models = HashMap::new();
        selected_models.insert(
            options.character.as_str().to_string(),
            options.character_model.clone(),
        );
        // Hosting resolution (`hosting` in `startup-selection.ts`):
        // derive the family from the product prefix and the Q1
        // protocol from the options.
        let product = options.product.as_str();
        let family = if product.starts_with("q3-") {
            GameFamily::Q3
        } else if product.starts_with("q2-") {
            GameFamily::Q2
        } else if product.starts_with("q1-") {
            GameFamily::Q1
        } else {
            GameFamily::Q1
        };
        let quakeworld = product.contains("quakeworld")
            || options
                .movement_product
                .as_deref()
                .is_some_and(|value| value.contains("quakeworld"));
        let q2_kex = product.contains("kex")
            || matches!(options.q2_protocol, Some(crate::app_options::Q2Protocol::Kex { .. }));
        let hosting = match &options.network {
            crate::app_options::NetworkConfig::NativeServer { port, .. }
            | crate::app_options::NetworkConfig::Q2Server { port, .. }
            | crate::app_options::NetworkConfig::UnifiedServer { port, .. } => {
                let kind = match &options.network {
                    crate::app_options::NetworkConfig::UnifiedServer { .. } => HostingKind::UnifiedServer,
                    _ => HostingKind::NativeServer,
                };
                Hosting::with_protocol(kind, *port as u32, family, quakeworld, options.q1_protocol)
            }
            _ => Hosting::offline(family, q2_kex, quakeworld),
        };
        FrontendDraft {
            values,
            selected_models,
            display: DisplaySelection {
                width: options.width,
                height: options.height,
                gamma: options.gamma,
            },
            display_overrides_consumed: false,
            character_family: options.character,
            hosting,
        }
    }

    pub fn value(&self, field: FrontendField) -> &str {
        self.values.get(&field).map(String::as_str).unwrap_or("")
    }

    pub fn display(&self) -> &DisplaySelection {
        &self.display
    }

    pub fn display_overrides_consumed(&self) -> bool {
        self.display_overrides_consumed
    }

    /// `hosting` in `startup-selection.ts`: the resolved hosting
    /// selection (kind, port, Q1 protocol) for the current draft.
    pub fn hosting(&self) -> &Hosting {
        &self.hosting
    }

    /// `setHosting` in `startup-selection.ts`: validates the port,
    /// promotes a singleplayer draft to deathmatch (Q3) or coop
    /// (others) when a server kind is selected, and records the
    /// new hosting. The Q1 protocol is preserved only for native
    /// servers (`q1Protocol` leg).
    pub fn set_hosting(&mut self, hosting: Hosting) -> Result<(), String> {
        hosting.validate()?;
        if hosting.kind != HostingKind::Offline && self.value(FrontendField::Mode) == "singleplayer" {
            let promoted = match self.character_family {
                GameFamily::Q3 => "deathmatch",
                _ => "coop",
            };
            self.values.insert(FrontendField::Mode, promoted.to_string());
        }
        self.hosting = hosting;
        Ok(())
    }

    /// `setDisplay` in `startup-selection.ts`.
    pub fn set_display(&mut self, width: i64, height: i64, gamma: f64) -> Result<(), String> {
        if !(1..=16384).contains(&width)
            || !(1..=16384).contains(&height)
            || !gamma.is_finite()
            || !(0.5..=3.0).contains(&gamma)
        {
            return Err("Invalid display settings".to_string());
        }
        self.display = DisplaySelection {
            width,
            height,
            gamma,
        };
        self.display_overrides_consumed = true;
        Ok(())
    }

    /// `select` in `startup-selection.ts`: validates against the catalog
    /// choice table, then applies the field cascades (product/map reset,
    /// enemies reset, mode/rules compatibility, model memory, skin
    /// reconciliation, character model preference).
    pub fn select(
        &mut self,
        field: FrontendField,
        id: &str,
        catalog: &SelectionCatalog<'_>,
    ) -> Result<(), String> {
        let selected = catalog
            .field_choices
            .iter()
            .find(|choice| choice.id == id)
            .ok_or_else(|| format!("Unknown {} selection: {}", field.name(), id))?;
        if let Some(reason) = &selected.unavailable {
            return Err(reason.clone());
        }
        if field == FrontendField::Enemies && catalog.geometry_family == GameFamily::Q3 {
            self.values.insert(field, id.to_string());
            return Ok(());
        }
        self.values.insert(field, id.to_string());
        if field == FrontendField::Product {
            self.values
                .insert(FrontendField::MapProduct, id.to_string());
            self.values
                .insert(FrontendField::Map, catalog.default_map.to_string());
            if catalog.product_family == GameFamily::Q3 {
                self.values
                    .insert(FrontendField::Enemies, "native".to_string());
            }
        }
        if field == FrontendField::MapProduct {
            self.values
                .insert(FrontendField::Map, catalog.default_map.to_string());
            if catalog.geometry_family != GameFamily::Q3
                && !matches!(self.value(FrontendField::Enemies), "native" | "custom")
            {
                self.values
                    .insert(FrontendField::Enemies, "native".to_string());
            }
        }
        if matches!(field, FrontendField::Mode | FrontendField::Product) {
            let mode = self.value(FrontendField::Mode).to_string();
            let rules = self.value(FrontendField::Rules).to_string();
            if (catalog.rules_unavailable)(&mode, &rules).is_some() {
                self.values
                    .insert(FrontendField::Rules, "standard".to_string());
            }
        }
        if field == FrontendField::Model {
            let character = self.value(FrontendField::Character).to_string();
            self.selected_models.insert(character, id.to_string());
        }
        if matches!(field, FrontendField::Model | FrontendField::Character) {
            let skin = self.value(FrontendField::Skin).to_string();
            if !skin.is_empty() && !catalog.skins.iter().any(|choice| choice.id == skin) {
                self.values.insert(FrontendField::Skin, String::new());
            }
        }
        if field == FrontendField::Character {
            self.character_family = catalog.character_family;
            let character = self.value(FrontendField::Character).to_string();
            let preferred_model = self
                .selected_models
                .get(&character)
                .cloned()
                .unwrap_or_else(|| match catalog.character_family {
                    GameFamily::Q1 => "player".to_string(),
                    GameFamily::Q2 => "male".to_string(),
                    GameFamily::Q3 => "sarge".to_string(),
                });
            let model = catalog
                .models
                .iter()
                .find(|choice| choice.id == preferred_model)
                .map(|choice| choice.id.clone())
                .or_else(|| catalog.models.first().map(|choice| choice.id.clone()))
                .unwrap_or_default();
            self.values.insert(FrontendField::Model, model.clone());
            self.selected_models.insert(character, model);
        }
        Ok(())
    }

    /// `for (row of rows())` validation in `resolve()` (`startup-selection.ts`):
    /// every row's selected choice must exist and not be unavailable.
    /// The headless draft validates the static tables directly and the
    /// catalog-driven fields leniently (non-empty), matching the TS
    /// availability gate without a live catalog fetch. Labels match
    /// `rows()` (`<Label>: choose an installed option`).
    pub fn validate_rows(&self) -> Result<(), String> {
        fn field_label(field: FrontendField) -> &'static str {
            match field {
                FrontendField::Doppler => "Doppler",
                FrontendField::Environment => "Environment",
                FrontendField::Product => "Game / mod",
                FrontendField::MapProduct => "Map content",
                FrontendField::Map => "Starting map",
                FrontendField::Movement => "Movement",
                FrontendField::Character => "Character source",
                FrontendField::Model => "Character model",
                FrontendField::Skin => "Skin",
                FrontendField::TopColor => "Shirt color",
                FrontendField::BottomColor => "Pants color",
                FrontendField::Weapons => "Weapons",
                FrontendField::Enemies => "Enemies",
                FrontendField::Grapple => "Hook",
                FrontendField::GrappleStyle => "Hook style",
                FrontendField::Grenades => "Offhand grenades",
                FrontendField::Mode => "Game mode",
                FrontendField::Rules => "Match rules",
                FrontendField::Skill => "Difficulty",
                FrontendField::Seats => "Local players",
                FrontendField::Renderer => "Renderer",
            }
        }
        for field in FrontendField::all() {
            let value = self.value(field);
            let valid = match field {
                FrontendField::Doppler => matches!(value, "source" | "disabled"),
                FrontendField::Environment => !value.is_empty(),
                FrontendField::Product | FrontendField::MapProduct | FrontendField::Map => !value.is_empty(),
                FrontendField::Movement | FrontendField::Character => !value.is_empty(),
                FrontendField::Model => !value.is_empty(),
                FrontendField::Skin => true, // `""` is the Default choice
                FrontendField::TopColor | FrontendField::BottomColor => value
                    .parse::<i64>()
                    .is_ok_and(|color| (0..=13).contains(&color)),
                FrontendField::Weapons => value == "native" || !value.is_empty(),
                FrontendField::Enemies => matches!(value, "native" | "custom") || !value.is_empty(),
                FrontendField::Grapple => matches!(value, "native" | "disabled" | "slot" | "offhand"),
                FrontendField::GrappleStyle => !value.is_empty(),
                FrontendField::Grenades => matches!(value, "native" | "disabled" | "enabled"),
                FrontendField::Mode => matches!(value, "singleplayer" | "coop" | "deathmatch"),
                FrontendField::Rules => matches!(value, "standard" | "ctf" | "lmctf" | "tag" | "deathball" | "horde"),
                FrontendField::Skill => value.parse::<i64>().is_ok_and(|skill| (0..=3).contains(&skill)),
                FrontendField::Seats => value.parse::<i64>().is_ok_and(|seats| (1..=4).contains(&seats)),
                FrontendField::Renderer => matches!(value, "gl" | "cpu"),
            };
            if !valid {
                return Err(format!("{}: choose an installed option", field_label(field)));
            }
        }
        Ok(())
    }

    /// `get options` validation in `startup-selection.ts`: mode/renderer/
    /// rules/skill must be valid before a launch resolves.
    pub fn validate_launch_settings(&self) -> Result<(), String> {
        let mode = self.value(FrontendField::Mode);
        let renderer = self.value(FrontendField::Renderer);
        let rules = self.value(FrontendField::Rules);
        let skill: i64 = self
            .value(FrontendField::Skill)
            .parse()
            .map_err(|_| "Invalid startup settings".to_string())?;
        if !matches!(mode, "singleplayer" | "coop" | "deathmatch")
            || !matches!(renderer, "gl" | "cpu")
            || !matches!(
                rules,
                "standard" | "ctf" | "lmctf" | "tag" | "deathball" | "horde"
            )
            || !(0..=3).contains(&skill)
        {
            return Err("Invalid startup settings".to_string());
        }
        // Seats are part of the launch projection (1..=4) and are
        // validated as a row but also as a settings gate.
        let seats: i64 = self
            .value(FrontendField::Seats)
            .parse()
            .map_err(|_| "Invalid startup settings".to_string())?;
        if !(1..=4).contains(&seats) {
            return Err("Invalid startup settings".to_string());
        }
        // Display must be a valid `setDisplay` shape.
        let display = &self.display;
        if !(1..=16384).contains(&display.width)
            || !(1..=16384).contains(&display.height)
            || !display.gamma.is_finite()
            || !(0.5..=3.0).contains(&display.gamma)
        {
            return Err("Invalid startup settings".to_string());
        }
        Ok(())
    }

    /// Project the draft onto `ApplicationOptions` (`get options` in
    /// `startup-selection.ts`): PvP rules force deathmatch, hosting
    /// (including the Q1 protocol and server bind) is projected onto
    /// `network`, and the display slice carries across. Fails closed
    /// with `Invalid startup settings` rather than emitting a partial
    /// launch.
    pub fn build_options(&self, base: &ApplicationOptions) -> Result<ApplicationOptions, String> {
        self.validate_launch_settings()?;
        let draft_mode = self.value(FrontendField::Mode);
        let draft_rules =
            MatchRules::from_str(self.value(FrontendField::Rules)).unwrap_or(MatchRules::Standard);
        let mode = match draft_rules {
            MatchRules::Ctf | MatchRules::Lmctf | MatchRules::Tag | MatchRules::Deathball => {
                GameMode::Deathmatch
            }
            _ => GameMode::from_str(draft_mode).unwrap_or(GameMode::Singleplayer),
        };
        let mut options = base.clone();
        options.product = self.value(FrontendField::Product).to_string();
        let map_product = self.value(FrontendField::MapProduct);
        options.map_product = (!map_product.is_empty() && map_product != options.product.clone())
            .then(|| map_product.to_string());
        options.map = self.value(FrontendField::Map).to_string();
        options.movement_product = Some(self.value(FrontendField::Movement).to_string());
        options.character = self.character_family;
        options.character_model = self.value(FrontendField::Model).to_string();
        let skin = self.value(FrontendField::Skin);
        options.character_skin = (!skin.is_empty()).then(|| skin.to_string());
        options.character_top_color = self.value(FrontendField::TopColor).parse::<i64>().ok();
        options.character_bottom_color = self.value(FrontendField::BottomColor).parse::<i64>().ok();
        options.mode = mode;
        options.rules = Some(draft_rules);
        options.skill = self
            .value(FrontendField::Skill)
            .parse::<u8>()
            .map_err(|_| "Invalid startup settings".to_string())?;
        options.seats = self
            .value(FrontendField::Seats)
            .parse::<i64>()
            .map_err(|_| "Invalid startup settings".to_string())?;
        options.renderer =
            crate::app_options::ApplicationRenderer::from_str(self.value(FrontendField::Renderer))
                .ok_or_else(|| "Invalid startup settings".to_string())?;
        options.width = self.display.width;
        options.height = self.display.height;
        options.gamma = self.display.gamma;
        if self.display_overrides_consumed {
            options.display_overrides = crate::app_options::DisplayOverrides::default();
        }
        // Hosting resolution projection (`hosting`/`setHosting`
        // legs): offline stays offline, native/unified servers map
        // to the server `NetworkConfig` over the retained bind host
        // (`0.0.0.0` when the base was offline). The Q1 protocol
        // is carried only for native servers.
        self.hosting.validate()?;
        let (host, _port) = match &base.network {
            crate::app_options::NetworkConfig::NativeServer { host, port }
            | crate::app_options::NetworkConfig::Q2Server { host, port }
            | crate::app_options::NetworkConfig::UnifiedServer { host, port } => {
                (host.clone(), *port)
            }
            _ => ("0.0.0.0".to_string(), 0),
        };
        options.network = match self.hosting.kind {
            HostingKind::Offline => crate::app_options::NetworkConfig::Offline,
            HostingKind::NativeServer => crate::app_options::NetworkConfig::NativeServer {
                host,
                port: self.hosting.port as i64,
            },
            HostingKind::UnifiedServer => crate::app_options::NetworkConfig::UnifiedServer {
                host,
                port: self.hosting.port as i64,
            },
        };
        if self.hosting.kind == HostingKind::NativeServer && self.hosting.q1_protocol.is_some() {
            options.q1_protocol = self.hosting.q1_protocol;
        }
        Ok(options)
    }

    /// `resolve` in `startup-selection.ts`: validate the draft rows,
    /// project `ApplicationOptions`, then overlay the executable
    /// recipe (`ExecutableRecipe` presentation `environment`/`doppler`
    /// + QuakeWorld timing clocks + explicit rules). Hosting is
    /// validated and projected through [`Hosting`] in the same
    /// call (full validation path: rows + hosting + launch
    /// settings + doppler).
    pub fn resolve(
        &self,
        base_options: &ApplicationOptions,
        base_recipe: quake_contracts::content::ExecutableRecipe,
    ) -> Result<StartupLaunch, String> {
        // Row validation (TS `for (row of rows())` leg).
        if let Err(reason) = self.validate_rows() {
            return Err(reason);
        }
        // Hosting port validation (`setHosting` leg).
        if let Err(reason) = self.hosting.validate() {
            return Err(reason);
        }
        if let Err(reason) = self.validate_launch_settings() {
            return Err(reason);
        }
        let doppler = self.value(FrontendField::Doppler);
        if doppler != "source" && doppler != "disabled" {
            return Err("Invalid Doppler selection".to_string());
        }
        // Environment must be a known id (`rows()` table) or a
        // product id string; empty is a row failure already.
        let environment = self.value(FrontendField::Environment);
        if environment.is_empty() {
            return Err("Environment: choose an installed option".to_string());
        }
        let mut options = self.build_options(base_options)?;
        options.explicit_rules = crate::app_options::ExplicitRules {
            skill: true,
            mode: true,
            capacity: true,
        };
        let mut recipe = base_recipe;
        // Presentation projection (TS `environment` / `doppler` legs).
        let environment_value = self.value(FrontendField::Environment);
        recipe.presentation.environment = match environment_value {
            "disabled" => quake_contracts::content::EnvironmentSelection::Disabled,
            "audio-content" => quake_contracts::content::EnvironmentSelection::AudioContent,
            other => quake_contracts::content::EnvironmentSelection::Selected {
                resource: quake_contracts::content::ResourceRequest {
                    content: other.to_string(),
                    path: "sound/default.environments".to_string(),
                },
            },
        };
        recipe.presentation.doppler = match doppler {
            "disabled" => quake_contracts::content::DopplerSelection::Disabled,
            _ => quake_contracts::content::DopplerSelection::Source,
        };
        // QuakeWorld timing overrides (TS `timing` map legs):
        // movement `q1-quakeworld` -> `maximumCommandMilliseconds: 255`,
        // character `q1-quakeworld` -> `50`.
        let movement_product = self.value(FrontendField::Movement);
        let character_product = self.value(FrontendField::Character);
        for timing in &mut recipe.timing {
            if movement_product.contains("quakeworld")
                && timing.provider == format!("{}:movement", self.character_family_as_str())
            {
                timing.clock = quake_contracts::time::ClockProfile::Q1Quakeworld {
                    maximum_command_milliseconds: 255,
                };
            }
            if character_product.contains("quakeworld")
                && timing.provider == format!("{}:character", self.character_family_as_str())
            {
                timing.clock = quake_contracts::time::ClockProfile::Q1Quakeworld {
                    maximum_command_milliseconds: 50,
                };
            }
        }
        Ok(StartupLaunch { options, recipe })
    }

    /// Family name for the character source (for timing provider keys).
    fn character_family_as_str(&self) -> &'static str {
        match self.character_family {
            GameFamily::Q1 => "q1",
            GameFamily::Q2 => "q2",
            GameFamily::Q3 => "q3",
        }
    }

    /// `summary` in `startup-selection.ts`: one line per row except the
    /// renderer, each `<Label>: <choice label>`.
    pub fn summary_lines(&self, rows: &[SelectionRow]) -> Vec<String> {
        rows.iter()
            .filter(|row| row.field != FrontendField::Renderer)
            .map(|row| {
                let label_for = row
                    .choices
                    .iter()
                    .find(|choice| choice.id == row.value)
                    .map(|choice| choice.label.clone())
                    .unwrap_or_else(|| row.value.clone());
                format!("{}: {}", row.label, label_for)
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Live catalog discovery over `std::fs`
// (`prepareMaps` + `prepareMods` in `startup-selection.ts` over the
// `InstalledCatalog` product table: loose maps, loose player models
// and skins are enumerated from the corpus tree; archive members stay
// host-bound because the walk needs filenames only).
// ---------------------------------------------------------------------------

/// List directory entries as sorted file names (empty when the
/// directory is missing or unreadable; a missing install simply
/// holds no files, mirroring the TS `readdir` ENOENT legs).
fn sorted_names(dir: &std::path::Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    names
}

/// Live map choices for one product over `std::fs`
/// (`catalog.mapsFor` loose leg in `prepareMaps`): `*.bsp` files
/// under `<corpus>/<content_directory>/maps/` (or directly under
/// `<content_directory>` when the `maps` subdir is absent).
/// Choice ids are `maps/<name>` and labels are `<name>`; sorted
/// for determinism. Empty when no maps are installed.
pub fn discover_map_choices_live(
    corpus_root: &str,
    content_directory: &str,
) -> Vec<SelectionChoice> {
    let base = std::path::Path::new(corpus_root).join(content_directory);
    let maps_dir = base.join("maps");
    let mut files = Vec::new();
    if maps_dir.is_dir() {
        for name in sorted_names(&maps_dir) {
            if name.to_ascii_lowercase().ends_with(".bsp") {
                files.push(name);
            }
        }
    } else if base.is_dir() {
        for name in sorted_names(&base) {
            if name.to_ascii_lowercase().ends_with(".bsp") {
                files.push(name);
            }
        }
    }
    files.sort();
    files
        .into_iter()
        .map(|name| {
            let id = format!("maps/{name}");
            SelectionChoice::available(id, name.clone())
        })
        .collect()
}

/// Live character-model choices over `std::fs`
/// (`looseModels` in `prepareMaps`): Q2 `players/*/tris.md2`
/// plus Q3 `models/players/*.md3` under `<content_directory>`.
/// Choice ids are the product-relative paths.
pub fn discover_model_choices_live(
    corpus_root: &str,
    content_directory: &str,
) -> Vec<SelectionChoice> {
    let base = std::path::Path::new(corpus_root).join(content_directory);
    let mut ids = Vec::new();
    // Q2 loose player models: players/<name>/tris.md2.
    let players = base.join("players");
    if players.is_dir() {
        for name in sorted_names(&players) {
            let dir = players.join(&name);
            if dir.is_dir() && dir.join("tris.md2").exists() {
                ids.push(format!("players/{name}/tris.md2"));
            }
        }
    }
    // Q3 player models: models/players/*.md3.
    let q3_players = base.join("models").join("players");
    if q3_players.is_dir() {
        for name in sorted_names(&q3_players) {
            if name.to_ascii_lowercase().ends_with(".md3") {
                ids.push(format!("models/players/{name}"));
            }
        }
    }
    ids.sort();
    ids.into_iter()
        .map(|id| SelectionChoice::available(id.clone(), id.clone()))
        .collect()
}

/// Live skin choices over `std::fs`: `*.pcx` skins beside the
/// player models (`players/*/skin.pcx` and `models/players/*.pcx`).
/// Choice ids are the product-relative paths.
pub fn discover_skin_choices_live(
    corpus_root: &str,
    content_directory: &str,
) -> Vec<SelectionChoice> {
    let base = std::path::Path::new(corpus_root).join(content_directory);
    let mut ids = Vec::new();
    let players = base.join("players");
    if players.is_dir() {
        for name in sorted_names(&players) {
            let dir = players.join(&name);
            if !dir.is_dir() {
                continue;
            }
            for file in sorted_names(&dir) {
                if file.to_ascii_lowercase().ends_with(".pcx") {
                    ids.push(format!("players/{name}/{file}"));
                }
            }
        }
    }
    let q3_players = base.join("models").join("players");
    if q3_players.is_dir() {
        for name in sorted_names(&q3_players) {
            if name.to_ascii_lowercase().ends_with(".pcx") {
                ids.push(format!("models/players/{name}"));
            }
        }
    }
    ids.sort();
    ids.into_iter()
        .map(|id| {
            let label = std::path::Path::new(&id)
                .file_name()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| id.clone());
            SelectionChoice::available(id, label)
        })
        .collect()
}

/// Live product choices from the installed-products table
/// (`productChoice` in `startup-selection.ts`): installed
/// products are selectable; missing ones carry the unavailable
/// reason naming the content directory from the expectation
/// table.
pub fn live_product_choices(
    catalog: &quake_content::catalog_products::InstalledCatalog,
) -> Vec<SelectionChoice> {
    let expectations = quake_content::catalog_products::EXPECTED_PRODUCTS;
    catalog
        .products
        .iter()
        .map(|product| {
            if product.installed {
                SelectionChoice::available(product.id.clone(), product.id.clone())
            } else {
                let expectation = expectations.iter().find(|e| e.id == product.id);
                let reason = expectation
                    .map(|e| format!("Install {}.{} (missing game data)", e.title, e.content_directory))
                    .unwrap_or_else(|| "Install game data".to_string());
                SelectionChoice::unavailable(product.id.clone(), product.id.clone(), reason)
            }
        })
        .collect()
}

/// Live choice table for one field over `std::fs`: maps, models
/// and skins enumerate the corpus tree for the product's
/// content directory; products enumerate the installed catalog;
/// all other fields fall back to empty (the host supplies the
/// static tables for modes/rules/skill and the like).
pub fn live_choices_for_field(
    field: FrontendField,
    catalog: &quake_content::catalog_products::InstalledCatalog,
    corpus_root: &str,
    product_id: &str,
) -> Vec<SelectionChoice> {
    let expectation = quake_content::catalog_products::EXPECTED_PRODUCTS
        .iter()
        .find(|e| e.id == product_id);
    let content_directory = expectation.map(|e| e.content_directory).unwrap_or("");
    match field {
        FrontendField::Product | FrontendField::MapProduct => live_product_choices(catalog),
        FrontendField::Map => {
            if content_directory.is_empty() {
                Vec::new()
            } else {
                discover_map_choices_live(corpus_root, content_directory)
            }
        }
        FrontendField::Model => discover_model_choices_live(corpus_root, content_directory),
        FrontendField::Skin => discover_skin_choices_live(corpus_root, content_directory),
        FrontendField::Character => {
            // Character choices are the family products (q1/q2/q3).
            let mut choices = Vec::new();
            for family in ["q1", "q2", "q3"] {
                choices.push(SelectionChoice::available(family.to_string(), family.to_string()));
            }
            choices
        }
        FrontendField::Mode => vec![
            SelectionChoice::available("singleplayer", "Single player"),
            SelectionChoice::available("coop", "Cooperative"),
            SelectionChoice::available("deathmatch", "Deathmatch"),
        ],
        FrontendField::Rules => vec![
            SelectionChoice::available("standard", "Standard"),
            SelectionChoice::available("ctf", "Capture the Flag"),
            SelectionChoice::available("lmctf", "Loki's Minions CTF"),
            SelectionChoice::available("tag", "Tag"),
            SelectionChoice::available("deathball", "Deathball"),
            SelectionChoice::available("horde", "Horde"),
        ],
        FrontendField::Skill => vec![
            SelectionChoice::available("0", "Easy"),
            SelectionChoice::available("1", "Normal"),
            SelectionChoice::available("2", "Hard"),
            SelectionChoice::available("3", "Nightmare"),
        ],
        FrontendField::Seats => vec![
            SelectionChoice::available("1", "1"),
            SelectionChoice::available("2", "2"),
            SelectionChoice::available("3", "3"),
            SelectionChoice::available("4", "4"),
        ],
        FrontendField::Renderer => vec![
            SelectionChoice::available("gl", "OpenGL"),
            SelectionChoice::available("cpu", "Software"),
        ],
        FrontendField::Doppler => vec![
            SelectionChoice::available("source", "Game default"),
            SelectionChoice::available("disabled", "Off"),
        ],
        FrontendField::Environment => vec![
            SelectionChoice::available("disabled", "Off"),
            SelectionChoice::available("audio-content", "Game default"),
            SelectionChoice::available("q2-rerelease-baseq2", "Quake II environments"),
        ],
        FrontendField::Movement => vec![
            SelectionChoice::available("q1", "Quake"),
            SelectionChoice::available("q2", "Quake II"),
            SelectionChoice::available("q3", "Quake III Arena"),
        ],
        FrontendField::Weapons => {
            let mut choices = vec![SelectionChoice::available("native", "Native weapons")];
            choices.extend(live_product_choices(catalog));
            choices
        }
        FrontendField::Enemies => vec![
            SelectionChoice::available("native", "Native enemies"),
            SelectionChoice::available("custom", "Custom roster"),
        ],
        FrontendField::Grapple | FrontendField::GrappleStyle => vec![
            SelectionChoice::available("native", "Native"),
            SelectionChoice::available("disabled", "Off"),
            SelectionChoice::available("slot", "Weapon slot"),
            SelectionChoice::available("offhand", "Offhand"),
        ],
        FrontendField::Grenades => vec![
            SelectionChoice::available("native", "Native"),
            SelectionChoice::available("disabled", "Off"),
            SelectionChoice::available("enabled", "On"),
        ],
        FrontendField::TopColor | FrontendField::BottomColor => (0..16)
            .map(|color| {
                SelectionChoice::available(color.to_string(), color.to_string())
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> ApplicationOptions {
        ApplicationOptions::default()
    }

    #[test]
    fn field_names_roundtrip() {
        assert_eq!(FrontendField::all().len(), 21);
        for field in FrontendField::all() {
            assert_eq!(FrontendField::from_name(field.name()), Some(field));
        }
        assert_eq!(FrontendField::MapProduct.name(), "mapProduct");
        assert_eq!(
            FrontendField::from_name("topColor"),
            Some(FrontendField::TopColor)
        );
        assert_eq!(FrontendField::from_name("nope"), None);
    }

    #[test]
    fn draft_seeds_from_options() {
        let draft = FrontendDraft::from_options(&options());
        assert_eq!(draft.value(FrontendField::Product), "q2-classic-baseq2");
        assert_eq!(draft.value(FrontendField::Mode), "singleplayer");
        assert_eq!(draft.value(FrontendField::Rules), "standard");
        assert_eq!(draft.value(FrontendField::Skill), "1");
        assert_eq!(draft.value(FrontendField::Renderer), "gl");
        assert_eq!(draft.value(FrontendField::Doppler), "source");
        assert_eq!(draft.display().width, 960);
        assert!(!draft.display_overrides_consumed());
    }

    #[test]
    fn draft_rules_from_product_suffix() {
        let mut opts = options();
        opts.product = "q2-classic-ctf".to_string();
        assert_eq!(
            FrontendDraft::from_options(&opts).value(FrontendField::Rules),
            "ctf"
        );
        opts.product = "q2-classic-lmctf".to_string();
        assert_eq!(
            FrontendDraft::from_options(&opts).value(FrontendField::Rules),
            "lmctf"
        );
    }

    #[test]
    fn select_rejects_unknown_and_unavailable() {
        let mut draft = FrontendDraft::from_options(&options());
        let catalog = SelectionCatalog::default();
        assert!(draft.select(FrontendField::Mode, "coop", &catalog).is_err());
        let choices = vec![
            SelectionChoice::available("coop", "Cooperative"),
            SelectionChoice::unavailable("ctf", "Capture the Flag", "Missing data"),
        ];
        let catalog = SelectionCatalog {
            field_choices: &choices,
            ..SelectionCatalog::default()
        };
        assert!(draft.select(FrontendField::Mode, "coop", &catalog).is_ok());
        let error = draft
            .select(FrontendField::Rules, "ctf", &catalog)
            .unwrap_err();
        assert_eq!(error, "Missing data");
        assert_eq!(draft.value(FrontendField::Rules), "standard");
    }

    #[test]
    fn product_change_resets_map_and_q3_enemies() {
        let mut draft = FrontendDraft::from_options(&options());
        let choices = vec![SelectionChoice::available("q3-baseq3", "Quake III Arena")];
        let catalog = SelectionCatalog {
            field_choices: &choices,
            default_map: "maps/arena.bsp",
            product_family: GameFamily::Q3,
            ..SelectionCatalog::default()
        };
        draft
            .select(FrontendField::Product, "q3-baseq3", &catalog)
            .unwrap();
        assert_eq!(draft.value(FrontendField::MapProduct), "q3-baseq3");
        assert_eq!(draft.value(FrontendField::Map), "maps/arena.bsp");
        assert_eq!(draft.value(FrontendField::Enemies), "native");
    }

    #[test]
    fn mode_change_resets_incompatible_rules() {
        let mut draft = FrontendDraft::from_options(&options());
        draft.values.insert(FrontendField::Rules, "ctf".to_string());
        let choices = vec![SelectionChoice::available("singleplayer", "Single player")];
        let unavailable = |mode: &str, rules: &str| -> Option<String> {
            if mode == "singleplayer" && rules != "standard" {
                Some("Requires deathmatch".to_string())
            } else {
                None
            }
        };
        let catalog = SelectionCatalog {
            field_choices: &choices,
            rules_unavailable: &unavailable,
            ..SelectionCatalog::default()
        };
        draft
            .select(FrontendField::Mode, "singleplayer", &catalog)
            .unwrap();
        assert_eq!(draft.value(FrontendField::Rules), "standard");
    }

    #[test]
    fn character_change_prefers_remembered_model() {
        let mut draft = FrontendDraft::from_options(&options());
        let models = vec![
            SelectionChoice::available("player", "Player"),
            SelectionChoice::available("male", "Male"),
        ];
        let chars = vec![
            SelectionChoice::available("q1", "Quake"),
            SelectionChoice::available("q2", "Quake II"),
        ];
        draft
            .selected_models
            .insert("q2".to_string(), "male".to_string());
        let catalog = SelectionCatalog {
            field_choices: &chars,
            models: &models,
            character_family: GameFamily::Q2,
            ..SelectionCatalog::default()
        };
        draft
            .select(FrontendField::Character, "q2", &catalog)
            .unwrap();
        assert_eq!(draft.value(FrontendField::Model), "male");
        // Unknown character with no memory falls back to family default.
        let catalog_q1 = SelectionCatalog {
            field_choices: &chars,
            models: &models,
            character_family: GameFamily::Q1,
            ..SelectionCatalog::default()
        };
        draft
            .select(FrontendField::Character, "q1", &catalog_q1)
            .unwrap();
        assert_eq!(draft.value(FrontendField::Model), "player");
    }

    #[test]
    fn skin_reconciled_when_missing_from_catalog() {
        let mut draft = FrontendDraft::from_options(&options());
        draft.values.insert(FrontendField::Skin, "gone".to_string());
        let models = vec![SelectionChoice::available("male", "Male")];
        let skins = vec![SelectionChoice::available("fresh", "Fresh")];
        let chars = vec![SelectionChoice::available("q2", "Quake II")];
        let catalog = SelectionCatalog {
            field_choices: &chars,
            models: &models,
            skins: &skins,
            ..SelectionCatalog::default()
        };
        draft
            .select(FrontendField::Character, "q2", &catalog)
            .unwrap();
        assert_eq!(draft.value(FrontendField::Skin), "");
    }

    #[test]
    fn hosting_ports_and_validation() {
        assert_eq!(Hosting::offline(GameFamily::Q3, false, false).port, 27960);
        assert_eq!(Hosting::offline(GameFamily::Q2, false, false).port, 27910);
        assert_eq!(Hosting::offline(GameFamily::Q2, true, false).port, 5069);
        assert_eq!(Hosting::offline(GameFamily::Q1, false, true).port, 27500);
        assert_eq!(Hosting::offline(GameFamily::Q1, false, false).port, 26000);
        let server = Hosting::for_network(
            HostingKind::NativeServer,
            12345,
            GameFamily::Q1,
            false,
            false,
        );
        assert_eq!(server.port, 12345);
        assert!(Hosting {
            kind: HostingKind::UnifiedServer,
            port: 0,
            q1_protocol: None
        }
        .validate()
        .is_err());
        assert!(Hosting {
            kind: HostingKind::UnifiedServer,
            port: 65536,
            q1_protocol: None
        }
        .validate()
        .is_err());
        assert!(Hosting {
            kind: HostingKind::UnifiedServer,
            port: 1,
            q1_protocol: None
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn display_validation() {
        let mut draft = FrontendDraft::from_options(&options());
        assert!(draft.set_display(0, 600, 1.0).is_err());
        assert!(draft.set_display(960, 600, 0.2).is_err());
        assert!(draft.set_display(960, 600, 3.5).is_err());
        assert!(draft.set_display(960, 600, f64::NAN).is_err());
        assert!(draft.set_display(16384, 16384, 3.0).is_ok());
        assert!(draft.display_overrides_consumed());
    }

    #[test]
    fn build_options_forces_deathmatch_for_pvp_rules() {
        let mut draft = FrontendDraft::from_options(&options());
        draft.values.insert(FrontendField::Rules, "ctf".to_string());
        draft
            .values
            .insert(FrontendField::Mode, "singleplayer".to_string());
        let built = draft.build_options(&options()).unwrap();
        assert_eq!(built.rules, Some(MatchRules::Ctf));
        assert_eq!(built.mode, GameMode::Deathmatch);
        assert_eq!(built.product, "q2-classic-baseq2");
    }

    #[test]
    fn build_options_fails_closed_on_bad_skill() {
        let mut draft = FrontendDraft::from_options(&options());
        draft.values.insert(FrontendField::Skill, "9".to_string());
        assert_eq!(
            draft.build_options(&options()).unwrap_err(),
            "Invalid startup settings"
        );
    }

    #[test]
    fn summary_skips_renderer_and_uses_labels() {
        let draft = FrontendDraft::from_options(&options());
        let rows = vec![
            SelectionRow {
                field: FrontendField::Mode,
                label: "Game mode".to_string(),
                value: "singleplayer".to_string(),
                choices: vec![SelectionChoice::available("singleplayer", "Single player")],
            },
            SelectionRow {
                field: FrontendField::Renderer,
                label: "Renderer".to_string(),
                value: "gl".to_string(),
                choices: vec![SelectionChoice::available("gl", "OpenGL")],
            },
        ];
        assert_eq!(
            draft.summary_lines(&rows),
            vec!["Game mode: Single player".to_string()]
        );
    }
}
