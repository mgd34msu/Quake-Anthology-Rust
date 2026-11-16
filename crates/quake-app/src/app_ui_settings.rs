// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings screens wiring over the cvar/input kernels.
//! Port of the screen-graph half of `src/ui/settings/index.ts`
//! (`SettingCategory`, `SettingBinding` kinds, `bindCvarSetting`,
//! `registerSettingsMenus`: category → group pages, slug, group order,
//! reset-confirm, scroll height, text-entry commit/cancel) plus the
//! input/audio/video binding tables from `settings/index.ts`,
//! `settings/bindings.ts`, `settings/services.ts`, and
//! `settings/accessibility.ts`, `settings/gameplay.ts`
//! (`bindGameplaySettings`, `resetGameplaySettings`) — over
//! `quake_core::cvars::CvarRegistry`,
//! [`crate::ui_controller::SettingSpec`] and
//! [`crate::settings_hosts`] kernels. The live `NativeUiController`
//! registration stays with the host; this module owns the page plan, the
//! cvar read/write translation, and the binding descriptors.
//!
//! NEEDS-LIB-REGISTRATION: pub mod app_ui_settings; in crates/quake-app/src/lib.rs

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarFlag, CvarRegistry, Q2CvarFlag};
use quake_core::numeric::native_atoi;

// ---------------------------------------------------------------------------
// Menu ids (settings/index.ts, startup-menu.ts)
// ---------------------------------------------------------------------------

/// Settings root menu.
pub const SETTINGS_ROOT_MENU: &str = "menu:settings:root";
/// Settings reset-confirm menu.
pub const SETTINGS_RESET_CONFIRM_MENU: &str = "menu:settings:reset-confirm";
/// Display settings menu (startup-menu.ts).
pub const SETTINGS_DISPLAY_MENU: &str = "menu:settings:display:0";
/// Input settings menu (startup-menu.ts).
pub const SETTINGS_INPUT_MENU: &str = "menu:settings:input:0";
/// Accessibility settings menu (startup-menu.ts).
pub const SETTINGS_ACCESSIBILITY_MENU: &str = "menu:settings:accessibility:0";
/// Gyro settings menu (settings/gyro.ts).
pub const SETTINGS_GYRO_MENU: &str = "menu:settings:gyro";
/// Server settings menu (settings/server.ts).
pub const SERVER_SETTINGS_MENU: &str = "menu:server:settings";
/// Server detail menu (settings/server.ts).
pub const SERVER_DETAIL_MENU: &str = "menu:server:detail";
/// Server profiles menu (settings/server.ts).
pub const SERVER_PROFILES_MENU: &str = "menu:server:profiles";
/// Bindings menu (settings/bindings.ts).
pub const BINDINGS_MENU: &str = "menu:bindings:0";
/// Bindings conflict menu (settings/bindings.ts).
pub const BINDINGS_CONFLICT_MENU: &str = "menu:bindings:conflict";

/// Scroll row height for every settings page (`selected.length * 28`).
pub const SETTINGS_ROW_HEIGHT: usize = 28;

/// Scroll viewport for settings pages (x 64, y 92, w 512, h 308).
pub const SETTINGS_SCROLL_RECT: (f64, f64, f64, f64) = (64.0, 92.0, 512.0, 308.0);

// ---------------------------------------------------------------------------
// Categories and binding kinds (settings/index.ts)
// ---------------------------------------------------------------------------

/// `SettingCategory` in `settings/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingCategory {
    Display,
    Video,
    Audio,
    Input,
    Network,
    Accessibility,
    Language,
}

impl SettingCategory {
    pub fn id(self) -> &'static str {
        match self {
            SettingCategory::Display => "display",
            SettingCategory::Video => "video",
            SettingCategory::Audio => "audio",
            SettingCategory::Input => "input",
            SettingCategory::Network => "network",
            SettingCategory::Accessibility => "accessibility",
            SettingCategory::Language => "language",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingCategory::Display => "Display",
            SettingCategory::Video => "Graphics",
            SettingCategory::Audio => "Audio",
            SettingCategory::Input => "Controls",
            SettingCategory::Network => "Network",
            SettingCategory::Accessibility => "Accessibility",
            SettingCategory::Language => "Language",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().into_iter().find(|category| category.id() == id)
    }

    pub fn all() -> [SettingCategory; 7] {
        [
            SettingCategory::Display,
            SettingCategory::Video,
            SettingCategory::Audio,
            SettingCategory::Input,
            SettingCategory::Network,
            SettingCategory::Accessibility,
            SettingCategory::Language,
        ]
    }
}

/// `SettingBinding` kind discriminant in `settings/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Toggle,
    Slider,
    Choice,
    TextEntry,
    Button,
}

/// One settings binding descriptor (`SettingBinding` in
/// `settings/index.ts`): the host applies read/write; this module plans
/// the pages and translates cvar values.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingBinding {
    pub id: String,
    pub label: String,
    pub category: SettingCategory,
    pub group: Option<String>,
    pub kind: SettingKind,
    pub minimum: f64,
    pub maximum: f64,
    pub step: f64,
    pub maximum_length: usize,
}

impl SettingBinding {
    pub fn toggle(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind: SettingKind::Toggle,
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            maximum_length: 0,
        }
    }

    pub fn slider(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
        minimum: f64,
        maximum: f64,
        step: f64,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind: SettingKind::Slider,
            minimum,
            maximum,
            step,
            maximum_length: 0,
        }
    }

    pub fn choice(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind: SettingKind::Choice,
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            maximum_length: 0,
        }
    }

    pub fn text_entry(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
        maximum_length: usize,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind: SettingKind::TextEntry,
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            maximum_length,
        }
    }

    pub fn button(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind: SettingKind::Button,
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            maximum_length: 0,
        }
    }

    /// Cvar control id (`ui:settings:<name>` in `bindCvarSetting`).
    pub fn cvar_id(name: &str) -> String {
        format!("ui:settings:{name}")
    }
}

// ---------------------------------------------------------------------------
// Screen graph planning (registerSettingsMenus)
// ---------------------------------------------------------------------------

/// Group sort order (`groupOrder` in `registerSettingsMenus`): known groups
/// sort before unknown ones, which keep first-appearance order.
pub fn group_sort_key(group: &str) -> usize {
    const GROUP_ORDER: &[&str] = &[
        "Mouse",
        "Movement",
        "Weapons",
        "Gamepad",
        "Joystick",
        "MIDI",
        "Player assignment",
        "Output",
        "Music",
    ];
    GROUP_ORDER
        .iter()
        .position(|name| *name == group)
        .unwrap_or(GROUP_ORDER.len())
}

/// `slug` in `registerSettingsMenus`: lowercase, non-alphanumerics
/// collapse to `-`, edges trimmed.
pub fn group_slug(group: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true; // suppress leading dashes
    for ch in group.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

/// Category page id (`menu:settings:<category>:0`).
pub fn category_menu_id(category: SettingCategory) -> String {
    format!("menu:settings:{}:0", category.id())
}

/// Category/group page id (`menu:settings:<category>:<slug>`).
pub fn group_menu_id(category: SettingCategory, group: &str) -> String {
    format!("menu:settings:{}:{}", category.id(), group_slug(group))
}

/// Scroll content height for a page (`controls.length * 28`).
pub fn scroll_content_height(rows: usize) -> usize {
    rows * SETTINGS_ROW_HEIGHT
}

/// One planned settings page: menu id, title, and the bindings rendered on
/// it. `group_links` lists the groups the category hub navigates to (empty
/// for group pages and single-page categories); the `Back` control is
/// appended by the definition builder, as in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsPage {
    pub menu_id: String,
    pub title: String,
    pub bindings: Vec<SettingBinding>,
    pub group_links: Vec<String>,
}

impl SettingsPage {
    pub fn scroll_content_height(&self) -> usize {
        scroll_content_height(self.bindings.len() + self.group_links.len())
    }
}

/// Plan the category → group page graph (`registerSettingsMenus`): one
/// page per category, or one page per group plus a category hub listing
/// the groups first. Categories without bindings produce no pages, and the
/// root lists only categories with pages ([`settings_root_entries`]).
pub fn plan_settings_pages(bindings: &[SettingBinding]) -> Vec<SettingsPage> {
    let mut pages = Vec::new();
    for category in SettingCategory::all() {
        let selected: Vec<&SettingBinding> = bindings
            .iter()
            .filter(|binding| binding.category == category)
            .collect();
        if selected.is_empty() {
            continue;
        }
        let mut groups: Vec<String> = Vec::new();
        for binding in &selected {
            if let Some(group) = &binding.group {
                if !groups.contains(group) {
                    groups.push(group.clone());
                }
            }
        }
        groups.sort_by_key(|group| group_sort_key(group));
        let direct: Vec<SettingBinding> = selected
            .iter()
            .filter(|binding| binding.group.is_none())
            .map(|binding| (*binding).clone())
            .collect();
        if groups.is_empty() {
            pages.push(SettingsPage {
                menu_id: category_menu_id(category),
                title: category.label().to_string(),
                bindings: direct,
                group_links: Vec::new(),
            });
            continue;
        }
        for group in &groups {
            let page_bindings: Vec<SettingBinding> = selected
                .iter()
                .filter(|binding| binding.group.as_deref() == Some(group.as_str()))
                .map(|binding| (*binding).clone())
                .collect();
            pages.push(SettingsPage {
                menu_id: group_menu_id(category, group),
                title: group.clone(),
                bindings: page_bindings,
                group_links: Vec::new(),
            });
        }
        pages.push(SettingsPage {
            menu_id: category_menu_id(category),
            title: category.label().to_string(),
            bindings: direct,
            group_links: groups,
        });
    }
    pages
}

/// Root `Options` controls (`registerSettingsMenus` root): one
/// `(control_id, label, menu_id)` per category that has bindings. The LLM
/// and reset entries are appended by the host when present.
pub fn settings_root_entries(bindings: &[SettingBinding]) -> Vec<(String, String, String)> {
    SettingCategory::all()
        .into_iter()
        .filter(|category| bindings.iter().any(|binding| binding.category == *category))
        .map(|category| {
            (
                format!("ui:settings:category:{}", category.id()),
                category.label().to_string(),
                category_menu_id(category),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Cvar live translation (bindCvarSetting / bindEffectsVolume / video)
// ---------------------------------------------------------------------------

impl SettingBinding {
    /// `bindCvarSetting` spec for a cvar: kind + slider bounds.
    pub fn cvar_spec(
        id: impl Into<String>,
        label: impl Into<String>,
        category: SettingCategory,
        group: Option<String>,
        kind: SettingKind,
        minimum: f64,
        maximum: f64,
        step: f64,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            category,
            group,
            kind,
            minimum,
            maximum,
            step,
            maximum_length: 0,
        }
    }
}

/// `bindCvarSetting` read: `latchedValue ?? value`.
pub fn cvar_read(registry: &CvarRegistry, name: &str) -> Result<String, String> {
    let read = registry
        .get(name)
        .ok_or_else(|| format!("Settings cvar was unregistered: {name}"))?;
    Ok(read.latched_value.clone().unwrap_or(read.value))
}

/// `bindCvarSetting` enabled gate: dialect read-only/init flags.
pub fn cvar_editable(registry: &CvarRegistry, name: &str) -> bool {
    let Some(read) = registry.get(name) else {
        return false;
    };
    let readonly_flags = match registry.dialect {
        CommandDialect::Q3 => CvarFlag::ReadOnly.as_u32() | CvarFlag::Init.as_u32(),
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => Q2CvarFlag::NoSet as u32,
        _ => 0,
    };
    read.flags & readonly_flags == 0
}

/// Toggle read (`Number(read()) !== 0`).
pub fn cvar_toggle_read(registry: &CvarRegistry, name: &str) -> Result<bool, String> {
    Ok(cvar_read(registry, name)?.parse::<f64>().unwrap_or(0.0) != 0.0)
}

/// Toggle write (`"1"` / `"0"`). An unregistered cvar fails closed.
pub fn cvar_toggle_write(
    registry: &mut CvarRegistry,
    name: &str,
    value: bool,
) -> Result<(), String> {
    cvar_read(registry, name)?;
    registry.set(name, if value { "1" } else { "0" });
    Ok(())
}

/// Slider read (`Number(read())`).
pub fn cvar_slider_read(registry: &CvarRegistry, name: &str) -> Result<f64, String> {
    Ok(cvar_read(registry, name)?.parse::<f64>().unwrap_or(0.0))
}

/// Slider write: clamps to min/max, formats without trailing noise.
pub fn cvar_slider_write(
    registry: &mut CvarRegistry,
    name: &str,
    value: f64,
    minimum: f64,
    maximum: f64,
) -> Result<(), String> {
    cvar_read(registry, name)?;
    let clamped = value.clamp(minimum, maximum);
    registry.set(name, &format!("{clamped}"));
    Ok(())
}

/// Choice write: rejects values outside the choice table
/// (`RangeError("Unknown cvar setting choice")`).
pub fn cvar_choice_write(
    registry: &mut CvarRegistry,
    name: &str,
    value: &str,
    choices: &[(&str, &str)],
) -> Result<(), String> {
    cvar_read(registry, name)?;
    if !choices.iter().any(|(id, _)| *id == value) {
        return Err("Unknown cvar setting choice".to_string());
    }
    registry.set(name, value);
    Ok(())
}

/// Text-entry draft with submit/cancel (`submitOnly` in `bindCvarSetting`):
/// the draft shadows the registry until submit or cancel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextDraft {
    draft: Option<String>,
}

impl TextDraft {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn read(&self, registry: &CvarRegistry, name: &str) -> Result<String, String> {
        match &self.draft {
            Some(draft) => Ok(draft.clone()),
            None => cvar_read(registry, name),
        }
    }

    pub fn write_draft(&mut self, value: String) {
        self.draft = Some(value);
    }

    pub fn submit(&mut self, registry: &mut CvarRegistry, name: &str) -> Result<(), String> {
        let Some(value) = self.draft.take() else {
            return Ok(());
        };
        cvar_read(registry, name)?;
        registry.set(name, &value);
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.draft = None;
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.is_some()
    }
}

// ---------------------------------------------------------------------------
// Binding tables (settings/index.ts bind* functions, ui_controller specs)
// ---------------------------------------------------------------------------

/// `bindEffectsVolume` (`services.ts`): Sound volume slider.
pub fn effects_volume_binding() -> SettingBinding {
    SettingBinding::slider(
        "ui:audio:effects",
        "Sound volume",
        SettingCategory::Audio,
        Some("Output".to_string()),
        0.0,
        1.0,
        0.05,
    )
}

/// `bindRendererSettings` (`services.ts`): renderer choice + apply.
pub fn renderer_choice_binding() -> SettingBinding {
    SettingBinding::choice(
        "ui:video:renderer",
        "Renderer",
        SettingCategory::Display,
        None,
    )
}

/// `bindRendererSettings` apply button (enabled when draft differs).
pub fn renderer_apply_binding() -> SettingBinding {
    SettingBinding::button(
        "ui:video:renderer-apply",
        "Apply renderer",
        SettingCategory::Display,
        None,
    )
}

/// `bindNativeVideoSettings` brightness slider (`r_gamma`).
pub fn brightness_binding() -> SettingBinding {
    SettingBinding::slider(
        "ui:video:brightness",
        "Brightness",
        SettingCategory::Display,
        None,
        0.5,
        3.0,
        0.05,
    )
}

/// `bindNativeVideoSettings` brightness reset (enabled when != 1).
pub fn brightness_reset_binding() -> SettingBinding {
    SettingBinding::button(
        "ui:video:brightness-reset",
        "Reset brightness",
        SettingCategory::Display,
        None,
    )
}

/// `bindNativeVideoSettings` resolution choice (enabled when not fullscreen).
pub fn resolution_binding() -> SettingBinding {
    SettingBinding::choice(
        "ui:video:resolution",
        "Window resolution",
        SettingCategory::Display,
        None,
    )
}

/// `bindNativeVideoSettings` custom width/height drafts (length 5).
pub fn custom_width_binding() -> SettingBinding {
    SettingBinding::text_entry(
        "ui:video:custom-width",
        "Custom width (320-8192)",
        SettingCategory::Display,
        None,
        5,
    )
}

/// Custom height draft (length 5).
pub fn custom_height_binding() -> SettingBinding {
    SettingBinding::text_entry(
        "ui:video:custom-height",
        "Custom height (200-8192)",
        SettingCategory::Display,
        None,
        5,
    )
}

/// `bindNativeVideoSettings` vsync toggle (gl + registry only).
pub fn vsync_binding() -> SettingBinding {
    SettingBinding::toggle(
        "ui:video:vsync",
        "Vertical sync",
        SettingCategory::Display,
        None,
    )
}

/// `bindAudioSettings` effects/music volume sliders. Control ids match
/// `settings/index.ts` (`ui:audio:effects`, `ui:audio:music`); groups
/// follow the TS table (`Output` / `Music`).
pub fn audio_settings_bindings() -> Vec<SettingBinding> {
    vec![
        SettingBinding::slider(
            "ui:audio:effects",
            "Effects volume",
            SettingCategory::Audio,
            Some("Output".to_string()),
            0.0,
            1.0,
            0.05,
        ),
        SettingBinding::slider(
            "ui:audio:music",
            "Music volume",
            SettingCategory::Audio,
            Some("Music".to_string()),
            0.0,
            1.0,
            0.05,
        ),
    ]
}

/// `bindPrimaryInputSettings` + `bindMouseMotionSettings` input bindings
/// with the TS control ids (`settings/index.ts`). Groups follow the TS
/// table (`Mouse` / `Movement`); labels and ranges come from the
/// `ui_controller` spec tables.
pub fn input_settings_bindings() -> Vec<SettingBinding> {
    use crate::ui_controller::{mouse_motion_specs, primary_input_specs};
    fn map_spec(spec: crate::ui_controller::SettingSpec, id: &str, group: &str) -> SettingBinding {
        match spec.kind {
            crate::ui_controller::SettingKind::Toggle => SettingBinding::toggle(
                id,
                spec.label,
                SettingCategory::Input,
                Some(group.to_string()),
            ),
            _ => SettingBinding::slider(
                id,
                spec.label,
                SettingCategory::Input,
                Some(group.to_string()),
                spec.minimum,
                spec.maximum,
                spec.step,
            ),
        }
    }
    let mut bindings = Vec::new();
    for spec in primary_input_specs() {
        let id = format!("ui:input:{}", spec.id);
        let group = spec.group.clone();
        bindings.push(map_spec(spec, &id, &group));
    }
    for spec in mouse_motion_specs() {
        let (id, group) = match spec.id.as_str() {
            "free-look" => ("ui:input:freelook".to_string(), "Movement"),
            "look-spring" => ("ui:input:lookspring".to_string(), "Movement"),
            "look-strafe" => ("ui:input:lookstrafe".to_string(), "Movement"),
            other => (format!("ui:input:{other}"), "Mouse"),
        };
        bindings.push(map_spec(spec, &id, group));
    }
    bindings
}

/// `SeatUiPreferences::bindings` (`settings/index.ts`): accessibility
/// sliders/toggles with the TS ranges and steps.
pub fn accessibility_bindings() -> Vec<SettingBinding> {
    vec![
        SettingBinding::choice(
            "ui:accessibility:typeface",
            "Typeface",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::choice(
            "ui:accessibility:colorMode",
            "Interface colors",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::slider(
            "ui:accessibility:hudScale",
            "HUD size",
            SettingCategory::Accessibility,
            None,
            0.5,
            1.5,
            0.05,
        ),
        SettingBinding::slider(
            "ui:accessibility:textScale",
            "Text size",
            SettingCategory::Accessibility,
            None,
            0.75,
            2.0,
            0.05,
        ),
        SettingBinding::slider(
            "ui:accessibility:menuScale",
            "Menu size",
            SettingCategory::Accessibility,
            None,
            0.75,
            1.0,
            0.05,
        ),
        SettingBinding::slider(
            "ui:accessibility:crosshairSize",
            "Crosshair size",
            SettingCategory::Accessibility,
            None,
            2.0,
            32.0,
            1.0,
        ),
        SettingBinding::toggle(
            "ui:accessibility:highContrast",
            "High contrast",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::toggle(
            "ui:accessibility:reducedFlashes",
            "Reduce HUD flashes",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::toggle(
            "ui:accessibility:captions",
            "Captions",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::toggle(
            "ui:accessibility:crosshair",
            "Crosshair",
            SettingCategory::Accessibility,
            None,
        ),
        SettingBinding::button(
            "ui:accessibility:reset",
            "Reset accessibility settings",
            SettingCategory::Accessibility,
            None,
        ),
    ]
}

/// `bindImageSettings` (`settings/images.ts`): replacement choice, formats,
/// mask text-entry, and five ImagetypeT usage toggles (skin/sprite/wall/
/// picture/sky bits 1/2/4/8/16).
pub fn image_settings_bindings() -> Vec<SettingBinding> {
    let mut bindings = vec![
        SettingBinding::choice(
            "ui:settings:r_override_textures",
            "Replacement images",
            SettingCategory::Video,
            None,
        ),
        SettingBinding::text_entry(
            "ui:settings:r_texture_formats",
            "Formats (source = default)",
            SettingCategory::Video,
            None,
            128,
        ),
        SettingBinding::text_entry(
            "ui:settings:r_texture_overrides",
            "Image types",
            SettingCategory::Video,
            None,
            12,
        ),
    ];
    for (usage, label) in [
        ("skin", "Replace model skins"),
        ("sprite", "Replace sprites"),
        ("wall", "Replace wall textures"),
        ("picture", "Replace pictures"),
        ("sky", "Replace sky images"),
    ] {
        bindings.push(SettingBinding::toggle(
            format!("ui:settings:image-{usage}"),
            label,
            SettingCategory::Video,
            None,
        ));
    }
    bindings
}

// ---------------------------------------------------------------------------
// Remaining `bind*` tables (settings/index.ts, services.ts, images.ts,
// console.ts): audio geometry / playlist / device / format, gamepad,
// model, console, and controller vibration.
// ---------------------------------------------------------------------------

/// `bindAudioGeometrySettings` (`settings/index.ts`): geometry sound
/// obstruction toggle. Empty without a registry (TS `null` leg).
pub fn audio_geometry_bindings(registry: Option<&CvarRegistry>) -> Vec<SettingBinding> {
    if registry.is_none() {
        return Vec::new();
    }
    vec![SettingBinding::cvar_spec(
        SettingBinding::cvar_id("s_geometryAcoustics"),
        "Geometry sound obstruction",
        SettingCategory::Audio,
        Some("Output".to_string()),
        SettingKind::Toggle,
        0.0,
        1.0,
        1.0,
    )]
}

/// `bindMusicPlaylistSettings` (`settings/index.ts`): shuffle toggle plus
/// the menu-track choice when a track supplier is present.
pub fn music_playlist_bindings(registry: Option<&CvarRegistry>, has_tracks: bool) -> Vec<SettingBinding> {
    if registry.is_none() {
        return Vec::new();
    }
    let mut bindings = vec![SettingBinding::cvar_spec(
        "ui:audio:shuffle",
        "Shuffle Quake II gameplay music",
        SettingCategory::Audio,
        Some("Music".to_string()),
        SettingKind::Toggle,
        0.0,
        1.0,
        1.0,
    )];
    if has_tracks {
        bindings.push(SettingBinding::cvar_spec(
            "ui:audio:menu-track",
            "Menu music",
            SettingCategory::Audio,
            Some("Music".to_string()),
            SettingKind::Choice,
            0.0,
            1.0,
            1.0,
        ));
    }
    bindings
}

/// `bindAudioSettings` output device choice (`settings/index.ts`, `Output`
/// group): `default` or `device:<name>`.
pub fn audio_device_bindings() -> Vec<SettingBinding> {
    vec![SettingBinding::choice(
        "ui:audio:device",
        "Output device",
        SettingCategory::Audio,
        Some("Output".to_string()),
    )]
}

/// `bindAudioSettings` output format choices (`settings/index.ts`, `Output`
/// group): sample rate, sample bits, and channels.
pub fn audio_format_bindings() -> Vec<SettingBinding> {
    vec![
        SettingBinding::choice(
            "ui:audio:rate",
            "Output sample rate",
            SettingCategory::Audio,
            Some("Output".to_string()),
        ),
        SettingBinding::choice(
            "ui:audio:bits",
            "Output sample bits",
            SettingCategory::Audio,
            Some("Output".to_string()),
        ),
        SettingBinding::choice(
            "ui:audio:channels",
            "Output channels",
            SettingCategory::Audio,
            Some("Output".to_string()),
        ),
    ]
}

/// `bindGamepadSettings` (`settings/index.ts`): per-stick curve choices,
/// outer thresholds, live previews, stick toggles, and the speed/deadzone/
/// curve/trigger/sensitivity sliders in the `Gamepad` group.
pub fn gamepad_bindings() -> Vec<SettingBinding> {
    let mut bindings = vec![
        SettingBinding::toggle(
            "ui:input:invert-controller",
            "Invert controller",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
        ),
        SettingBinding::toggle(
            "ui:input:swap-sticks",
            "Swap controller sticks",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
        ),
        SettingBinding::slider(
            "ui:input:look-speed",
            "Controller turn speed",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            30.0,
            720.0,
            10.0,
        ),
        SettingBinding::slider(
            "ui:input:pitch-speed",
            "Controller look speed",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            30.0,
            720.0,
            10.0,
        ),
        SettingBinding::slider(
            "ui:input:move-deadzone",
            "Move stick deadzone",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.0,
            0.5,
            0.01,
        ),
        SettingBinding::slider(
            "ui:input:look-deadzone",
            "Look stick deadzone",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.0,
            0.5,
            0.01,
        ),
        SettingBinding::slider(
            "ui:input:look-curve",
            "Look response curve",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.5,
            4.0,
            0.1,
        ),
        SettingBinding::slider(
            "ui:input:trigger",
            "Trigger threshold",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.05,
            0.95,
            0.05,
        ),
        SettingBinding::slider(
            "ui:input:move-curve",
            "Move response curve",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.5,
            4.0,
            0.1,
        ),
        SettingBinding::slider(
            "ui:input:forward-sensitivity",
            "Forward controller sensitivity",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.0,
            3.0,
            0.05,
        ),
        SettingBinding::slider(
            "ui:input:side-sensitivity",
            "Side controller sensitivity",
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.0,
            3.0,
            0.05,
        ),
    ];
    for stick in ["move", "look"] {
        let name = if stick == "move" { "Move" } else { "Look" };
        bindings.push(SettingBinding::choice(
            format!("ui:input:{stick}-curve-type"),
            format!("{name} deadzone shape"),
            SettingCategory::Input,
            Some("Gamepad".to_string()),
        ));
        bindings.push(SettingBinding::slider(
            format!("ui:input:{stick}-outer"),
            format!("{name} outer threshold"),
            SettingCategory::Input,
            Some("Gamepad".to_string()),
            0.0,
            0.49,
            0.01,
        ));
        for component in ["x", "y"] {
            bindings.push(SettingBinding::slider(
                format!("ui:input:{stick}-preview-{component}"),
                format!("{name} {} live", component.to_uppercase()),
                SettingCategory::Input,
                Some("Gamepad".to_string()),
                -1.0,
                1.0,
                0.01,
            ));
        }
    }
    bindings
}

/// `bindModelSettings` (`settings/images.ts`): enhanced-model toggles plus
/// the model-range text entry (submit-only).
pub fn model_settings_bindings() -> Vec<SettingBinding> {
    vec![
        SettingBinding::toggle(
            SettingBinding::cvar_id("r_enhancedmodels"),
            "Q1 enhanced models",
            SettingCategory::Video,
            None,
        ),
        SettingBinding::toggle(
            SettingBinding::cvar_id("gl_md5_load"),
            "Load Q2 enhanced models",
            SettingCategory::Video,
            None,
        ),
        SettingBinding::toggle(
            SettingBinding::cvar_id("gl_md5_use"),
            "Draw Q2 enhanced models",
            SettingCategory::Video,
            None,
        ),
        SettingBinding::text_entry(
            SettingBinding::cvar_id("r_model_distance"),
            "Model range (map units)",
            SettingCategory::Video,
            None,
            16,
        ),
    ]
}

/// `bindConsoleSettings` (`settings/console.ts`): console text-size choice
/// (`Auto` / `1x` / `2x` / `3x` / `4x`).
pub fn console_settings_bindings() -> Vec<SettingBinding> {
    vec![SettingBinding::cvar_spec(
        SettingBinding::cvar_id("con_scale"),
        "Console text size",
        SettingCategory::Accessibility,
        None,
        SettingKind::Choice,
        0.0,
        1.0,
        1.0,
    )]
}

/// `bindControllerVibration` (`settings/index.ts`): vibration toggle plus
/// strength slider in the `Gamepad` group.
pub fn vibration_bindings() -> Vec<SettingBinding> {
    use crate::ui_controller::{controller_vibration_specs, SettingKind as SpecKind};
    controller_vibration_specs()
        .into_iter()
        .map(|spec| match spec.kind {
            SpecKind::Toggle => SettingBinding::toggle(
                format!("ui:input:{}", spec.id),
                spec.label,
                SettingCategory::Input,
                Some("Gamepad".to_string()),
            ),
            _ => SettingBinding::slider(
                format!("ui:input:{}", spec.id),
                spec.label,
                SettingCategory::Input,
                Some("Gamepad".to_string()),
                spec.minimum,
                spec.maximum,
                spec.step,
            ),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Bindings menus (`registerBindingMenus` in `settings/bindings.ts`):
// search, action/key rows, add/remove/clear, scope toggle, reset
// confirmation, and the pending-conflict replace flow over
// `NativeUiController`.
// ---------------------------------------------------------------------------

/// `menu:bindings:reset` confirmation id (`bindings.ts`).
pub const BINDINGS_RESET_MENU: &str = "menu:bindings:reset";

/// One bindable action (`BindingAction` in `settings/bindings.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BindingActionInfo {
    pub id: String,
    pub label: String,
    pub target: quake_contracts::ui::InputBindingTarget,
}

/// One action/key row (`BindingRow` in `settings/bindings.ts`): the input
/// is `None` for unbound actions.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingRow {
    pub id: String,
    pub action_id: String,
    pub label: String,
    pub input: Option<quake_contracts::ui::PhysicalInput>,
    pub input_label: String,
}

impl BindingRow {
    /// Row id (`${action.id}:${JSON.stringify(input)}` in TS): action id
    /// plus the input label, or the bare action id when unbound.
    pub fn row_id(action_id: &str, input: Option<&quake_contracts::ui::PhysicalInput>) -> String {
        match input {
            Some(input) => format!("{action_id}:{}", crate::ui_controller::physical_input_label(input)),
            None => action_id.to_string(),
        }
    }
}

/// Bindings menu state (the `query`/`selected`/`pending` closures in
/// `settings/bindings.ts`).
#[derive(Clone, Debug, Default)]
pub struct BindingMenusState {
    pub query: String,
    pub selected: Option<String>,
    pub pending_input: Option<quake_contracts::ui::PhysicalInput>,
    pub pending_action_id: Option<String>,
    pub pending_previous: Option<String>,
}

impl BindingMenusState {
    pub fn new() -> Self {
        Self::default()
    }
    /// Keep rows whose `label + key` text matches every query term
    /// (`terms.every(...)` in the TS factory).
    pub fn rows(&self, bindings: &[quake_contracts::ui::InputBinding], actions: &[BindingActionInfo]) -> Vec<BindingRow> {
        let terms: Vec<String> = self.query.to_ascii_lowercase().split_whitespace().map(str::to_string).collect();
        let mut rows = Vec::new();
        for action in actions {
            let bound: Vec<&quake_contracts::ui::InputBinding> = bindings
                .iter()
                .filter(|binding| binding.target == action.target)
                .collect();
            let searchable = {
                let mut text = action.label.to_ascii_lowercase();
                for binding in &bound {
                    text.push(' ');
                    text.push_str(&crate::ui_controller::physical_input_label(&binding.input).to_ascii_lowercase());
                }
                text
            };
            if !terms.iter().all(|term| searchable.contains(term)) {
                continue;
            }
            if bound.is_empty() {
                let id = BindingRow::row_id(&action.id, None);
                rows.push(BindingRow {
                    id,
                    action_id: action.id.clone(),
                    label: action.label.clone(),
                    input: None,
                    input_label: "Unbound".to_string(),
                });
            } else {
                for binding in bound {
                    let id = BindingRow::row_id(&action.id, Some(&binding.input));
                    rows.push(BindingRow {
                        id,
                        action_id: action.id.clone(),
                        label: action.label.clone(),
                        input: Some(binding.input),
                        input_label: crate::ui_controller::physical_input_label(&binding.input),
                    });
                }
            }
        }
        rows
    }
    /// Normalize selection (`rows.find(...) ?? rows[0]` in TS).
    pub fn normalize_selected(&mut self, rows: &[BindingRow]) {
        match self.selected.clone() {
            Some(selected) if rows.iter().any(|row| row.id == selected) => {}
            _ => {
                self.selected = rows.first().map(|row| row.id.clone());
            }
        }
    }
    /// The selected row, if still present.
    pub fn current<'a>(&self, rows: &'a [BindingRow]) -> Option<&'a BindingRow> {
        rows.iter().find(|row| Some(&row.id) == self.selected.as_ref())
    }
    /// Arm a conflict for `pending` (`capture` conflict branch in TS).
    pub fn arm_conflict(&mut self, input: quake_contracts::ui::PhysicalInput, action_id: &str, previous_label: String) {
        self.pending_input = Some(input);
        self.pending_action_id = Some(action_id.to_string());
        self.pending_previous = Some(previous_label);
    }
    /// Clear a pending conflict (conflict close in TS).
    pub fn clear_pending(&mut self) {
        self.pending_input = None;
        self.pending_action_id = None;
        self.pending_previous = None;
    }
}

/// Bindings root definition (`registerBindingMenus` in `settings/bindings.ts`).
pub fn binding_menu_definition(state: &BindingMenusState, rows: &[BindingRow], reset_available: Option<bool>) -> crate::ui_legacy::UiMenuDefinition {
    use crate::ui_legacy::{UiEditFieldDefinition, UiItemDefinition, UiListBoxDefinition, UiRect, UiWindowFlag};
    fn item(id: &str, label: &str, rect: UiRect, item_type: i32, enabled: bool, action: Option<String>) -> UiItemDefinition {
        UiItemDefinition {
            name: Some(id.to_string()),
            text: Some(label.to_string()),
            item_type,
            rect,
            flags: UiWindowFlag::Visible.value(),
            not_selectable: !enabled,
            action,
            ..UiItemDefinition::default()
        }
    }
    let current = state.current(rows);
    let mut items = vec![
        UiItemDefinition {
            name: Some("ui:bindings:search".to_string()),
            text: Some("Search actions".to_string()),
            item_type: 4,
            rect: UiRect { x: 48.0, y: 80.0, width: 544.0, height: 28.0 },
            flags: UiWindowFlag::Visible.value(),
            edit: Some(UiEditFieldDefinition { max_chars: 80, ..UiEditFieldDefinition::default() }),
            ..UiItemDefinition::default()
        },
        item("ui:bindings:head", "Action", UiRect { x: 48.0, y: 112.0, width: 316.0, height: 24.0 }, 1, false, None),
        item("ui:bindings:key-head", "Key", UiRect { x: 364.0, y: 112.0, width: 228.0, height: 24.0 }, 1, false, None),
        UiItemDefinition {
            name: Some("ui:bindings:list".to_string()),
            text: Some("Bindings".to_string()),
            item_type: 6,
            rect: UiRect { x: 48.0, y: 136.0, width: 544.0, height: 240.0 },
            flags: UiWindowFlag::Visible.value(),
            not_selectable: rows.is_empty(),
            list: Some(UiListBoxDefinition { element_height: 24.0, ..UiListBoxDefinition::default() }),
            ..UiItemDefinition::default()
        },
        item("ui:bindings:add", "Add binding", UiRect { x: 48.0, y: 380.0, width: 176.0, height: 28.0 }, 1, current.is_some(), Some("bindings:add".to_string())),
        item("ui:bindings:remove", "Remove key", UiRect { x: 232.0, y: 380.0, width: 176.0, height: 28.0 }, 1, current.is_some_and(|row| row.input.is_some()), Some("bindings:remove".to_string())),
        item("ui:bindings:clear", "Clear action", UiRect { x: 416.0, y: 380.0, width: 176.0, height: 28.0 }, 1, current.is_some_and(|row| row.input.is_some()), Some("bindings:clear".to_string())),
    ];
    if let Some(available) = reset_available {
        items.push(item("ui:bindings:reset", "Reset bindings", UiRect { x: 416.0, y: 412.0, width: 176.0, height: 28.0 }, 1, available, Some(format!("{SETTINGS_OPEN_ACTION_PREFIX}{BINDINGS_RESET_MENU}"))));
    }
    items.push(item("ui:bindings:back", "Back", UiRect { x: 48.0, y: 412.0, width: 100.0, height: 28.0 }, 1, true, Some(SETTINGS_CLOSE_ACTION.to_string())));
    crate::ui_legacy::UiMenuDefinition {
        name: Some("Bindings".to_string()),
        full_screen: false,
        rect: UiRect { x: 48.0, y: 80.0, width: 544.0, height: 360.0 },
        items,
        ..crate::ui_legacy::UiMenuDefinition::default()
    }
}

/// Conflict definition (`menu:bindings:conflict` in `settings/bindings.ts`).
/// Requires a pending conflict (TS throws `No pending binding conflict`).
pub fn binding_conflict_definition(state: &BindingMenusState) -> Result<crate::ui_legacy::UiMenuDefinition, String> {
    use crate::ui_legacy::{UiItemDefinition, UiRect};
    let input = state.pending_input.clone().ok_or_else(|| "No pending binding conflict".to_string())?;
    let action_id = state.pending_action_id.clone().unwrap_or_default();
    let previous = state.pending_previous.clone().unwrap_or_default();
    let input_label = crate::ui_controller::physical_input_label(&input);
    let title = format!("{input_label} is already bound");
    let item = |id: &str, label: &str, row: usize, enabled: bool, action: Option<String>| UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 1,
        rect: UiRect { x: 64.0, y: 92.0 + row as f64 * 28.0, width: 512.0, height: 28.0 },
        flags: crate::ui_legacy::UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        action,
        ..UiItemDefinition::default()
    };
    Ok(crate::ui_legacy::UiMenuDefinition {
        name: Some(title),
        full_screen: false,
        rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
        items: vec![
            item("ui:bindings:old", &format!("Currently: {previous}"), 1, false, None),
            item("ui:bindings:new", &format!("Replace with: {action_id}"), 2, false, None),
            item("ui:bindings:cancel", "Cancel", 4, true, Some("bindings:cancel".to_string())),
            item("ui:bindings:replace", "Replace binding", 5, true, Some("bindings:replace".to_string())),
        ],
        ..crate::ui_legacy::UiMenuDefinition::default()
    })
}

/// Reset-confirmation definition (`menu:bindings:reset` in `bindings.ts`).
pub fn binding_reset_definition(reset_available: bool) -> crate::ui_legacy::UiMenuDefinition {
    use crate::ui_legacy::{UiItemDefinition, UiRect};
    let item = |id: &str, label: &str, row: usize, enabled: bool, action: Option<String>| UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 1,
        rect: UiRect { x: 64.0, y: 92.0 + row as f64 * 28.0, width: 512.0, height: 28.0 },
        flags: crate::ui_legacy::UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        action,
        ..UiItemDefinition::default()
    };
    crate::ui_legacy::UiMenuDefinition {
        name: Some("Restore this player's default bindings?".to_string()),
        full_screen: false,
        rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
        items: vec![
            item("ui:bindings:keep", "Keep bindings", 3, true, Some(SETTINGS_CLOSE_ACTION.to_string())),
            item("ui:bindings:restore", "Restore defaults", 4, reset_available, Some("bindings:restore".to_string())),
        ],
        ..crate::ui_legacy::UiMenuDefinition::default()
    }
}

/// Register the bindings root plus the reset confirmation (when
/// `reset_available` is `Some`) on a live
/// [`crate::ui_controller::NativeUiController`] (`registerBindingMenus` in
/// `settings/bindings.ts`). The conflict menu registers when a conflict is
/// pending (the host re-registers after arming one). Returns the registered
/// ids (root first). The host pushes live list rows through
/// [`crate::ui_controller::NativeUiController::set_control_list`].
pub fn register_binding_menus(
    controller: &mut crate::ui_controller::NativeUiController,
    actions: &[BindingActionInfo],
    state: &mut BindingMenusState,
    reset_available: Option<bool>,
) -> Result<Vec<String>, String> {
    let bindings = controller.bindings().to_vec();
    let rows = state.rows(&bindings, actions);
    state.normalize_selected(&rows);
    controller.register_menu(
        BINDINGS_MENU,
        binding_menu_definition(state, &rows, reset_available),
    )?;
    let mut ids = vec![BINDINGS_MENU.to_string()];
    if let Some(available) = reset_available {
        controller.register_menu(BINDINGS_RESET_MENU, binding_reset_definition(available))?;
        ids.push(BINDINGS_RESET_MENU.to_string());
    }
    if state.pending_input.is_some() {
        controller.register_menu(BINDINGS_CONFLICT_MENU, binding_conflict_definition(state)?)?;
        ids.push(BINDINGS_CONFLICT_MENU.to_string());
    }
    let list_rows = if rows.is_empty() {
        vec![crate::ui_controller::NativeListRow {
            id: "empty".to_string(),
            cells: vec!["No matching actions".to_string()],
            enabled: false,
        }]
    } else {
        rows
            .iter()
            .map(|row| crate::ui_controller::NativeListRow {
                id: row.id.clone(),
                cells: vec![row.label.clone(), row.input_label.clone()],
                enabled: true,
            })
            .collect()
    };
    let selected = state.selected.as_ref().and_then(|id| rows.iter().position(|row| &row.id == id));
    controller.set_control_list("ui:bindings:list", list_rows, selected);
    controller.set_control_text("ui:bindings:search", state.query.clone());
    Ok(ids)
}

/// Navigation outcome of one bindings action (`controller.openMenu` /
/// `controller.closeMenu` in `settings/bindings.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingActionEffect {
    pub open_menu: Option<&'static str>,
    pub close_menu: bool,
}

/// Apply one bindings button action (`bindings:*` scripts) against the
/// controller's bindings: `remove` unbinds the selected row's input,
/// `clear` unbinds every binding for the selected action, `replace` assigns
/// the pending conflict input to its action, `cancel` clears the pending
/// conflict, `restore` clears the pending state and selection for the
/// host-driven reset. `add` arms the host binding capture (see
/// [`crate::ui_controller::NativeUiController::capture_binding`]).
pub fn apply_binding_action(
    controller: &mut crate::ui_controller::NativeUiController,
    state: &mut BindingMenusState,
    actions: &[BindingActionInfo],
    action: &str,
) -> BindingActionEffect {
    let mut effect = BindingActionEffect::default();
    match action {
        "bindings:remove" => {
            let bindings = controller.bindings().to_vec();
            let rows = state.rows(&bindings, actions);
            if let Some(current) = state.current(&rows).cloned() {
                if let Some(input) = current.input {
                    controller.unbind(&input);
                }
            }
        }
        "bindings:clear" => {
            let bindings = controller.bindings().to_vec();
            let rows = state.rows(&bindings, actions);
            if let Some(current) = state.current(&rows).cloned() {
                if let Some(info) = actions.iter().find(|info| info.id == current.action_id) {
                    let inputs: Vec<quake_contracts::ui::PhysicalInput> = bindings
                        .iter()
                        .filter(|binding| binding.target == info.target)
                        .map(|binding| binding.input)
                        .collect();
                    for input in inputs {
                        controller.unbind(&input);
                    }
                }
            }
        }
        "bindings:replace" => {
            if let (Some(input), Some(action_id)) = (state.pending_input.clone(), state.pending_action_id.clone()) {
                if let Some(info) = actions.iter().find(|info| info.id == action_id) {
                    controller.bind(input, info.target.clone());
                    state.selected = Some(BindingRow::row_id(&action_id, controller.bindings().iter().find(|binding| binding.target == info.target).map(|binding| &binding.input)));
                }
            }
            state.clear_pending();
            effect.close_menu = true;
        }
        "bindings:cancel" => {
            state.clear_pending();
            effect.close_menu = true;
        }
        "bindings:restore" => {
            state.selected = None;
            state.clear_pending();
            effect.close_menu = true;
        }
        _ => {}
    }
    effect
}

// ---------------------------------------------------------------------------
// ImagetypeT mask helpers (settings/images.ts)
// ---------------------------------------------------------------------------

/// ImagetypeT bits in usage order (skin/sprite/wall/picture/sky).
pub const IMAGETYPE_BITS: [i64; 5] = [1, 2, 4, 8, 16];

/// Toggle one usage bit in a mask value.
pub fn mask_with(mask: i64, index: usize, enabled: bool) -> i64 {
    let bit = IMAGETYPE_BITS[index];
    if enabled {
        mask | bit
    } else {
        mask & !bit
    }
}

/// Read one usage bit.
pub fn mask_has(mask: i64, index: usize) -> bool {
    mask & IMAGETYPE_BITS[index] != 0
}

// ---------------------------------------------------------------------------
// Gameplay settings (`settings/gameplay.ts`: `bindGameplaySettings`,
// `resetGameplaySettings`). The TS bindings close over the registries;
// here the rows are descriptors plus the live helpers below (choices
// and packed-color read/write).
// ---------------------------------------------------------------------------

/// `GameplaySettingsSource.weaponPickupPolicy` in `settings/gameplay.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponPickupPolicy {
    Shared,
    SourceOwned,
}

/// `GameplaySettingsSource` in `settings/gameplay.ts`: the owning
/// registry plus an optional client registry (`client` defaults to
/// `cvars`, `source.client ?? source.cvars`).
pub struct GameplaySettingsSource<'a> {
    pub cvars: &'a CvarRegistry,
    pub client: Option<&'a CvarRegistry>,
    pub weapon_pickup_policy: WeaponPickupPolicy,
}

impl GameplaySettingsSource<'_> {
    /// `source.client ?? source.cvars`.
    pub fn client_registry(&self) -> &CvarRegistry {
        self.client.unwrap_or(self.cvars)
    }
}

/// Q2 rerelease autoswitch choices (`gameplay.ts`).
pub const GAMEPLAY_AUTOSWITCH_RERELEASE_CHOICES: &[(&str, &str)] = &[
    ("0", "Smart"),
    ("1", "Always"),
    ("2", "Except consumable weapons"),
    ("3", "Never"),
];

/// Q1 autoswitch choices (`gameplay.ts`).
pub const GAMEPLAY_AUTOSWITCH_Q1_CHOICES: &[(&str, &str)] = &[
    ("always", "Always"),
    ("new", "New weapons"),
    ("never", "Never"),
];

/// Quake color choices (`gameplay.ts`): ids and labels "0".."13".
pub const GAMEPLAY_COLOR_CHOICES: &[(&str, &str)] = &[
    ("0", "0"),
    ("1", "1"),
    ("2", "2"),
    ("3", "3"),
    ("4", "4"),
    ("5", "5"),
    ("6", "6"),
    ("7", "7"),
    ("8", "8"),
    ("9", "9"),
    ("10", "10"),
    ("11", "11"),
    ("12", "12"),
    ("13", "13"),
];

/// Q2 weapon-hand choices (`gameplay.ts`).
pub const GAMEPLAY_HAND_CHOICES: &[(&str, &str)] = &[
    ("0", "Right"),
    ("1", "Left"),
    ("2", "Center"),
];

/// Autoswitch cvar for a dialect (`gameplay.ts`): Q3 `cg_autoswitch`,
/// Q2 rerelease `autoswitch`, Q1 `qts_weapon_autoswitch`; Q2 classic
/// has none.
pub fn autoswitch_cvar(dialect: CommandDialect) -> Option<&'static str> {
    match dialect {
        CommandDialect::Q3 => Some("cg_autoswitch"),
        CommandDialect::Q2Rerelease => Some("autoswitch"),
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => Some("qts_weapon_autoswitch"),
        CommandDialect::Q2Classic => None,
    }
}

/// Autoswitch choice table for a dialect (`gameplay.ts`): the Q2
/// rerelease numeric table, the Q1 named table; Q3 (toggle) and Q2
/// classic (absent) have none.
pub fn autoswitch_choices(dialect: CommandDialect) -> Option<&'static [(&'static str, &'static str)]> {
    match dialect {
        CommandDialect::Q2Rerelease => Some(GAMEPLAY_AUTOSWITCH_RERELEASE_CHOICES),
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => Some(GAMEPLAY_AUTOSWITCH_Q1_CHOICES),
        CommandDialect::Q3 | CommandDialect::Q2Classic => None,
    }
}

/// Netquake color cvar (`gameplay.ts`): `color`, falling back to
/// `_cl_color` when unregistered.
pub fn gameplay_color_cvar(client: &CvarRegistry) -> &'static str {
    if client.get("color").is_none() {
        "_cl_color"
    } else {
        "color"
    }
}

/// Netquake packed-color read (`gameplay.ts`): `min(13, (atoi >> shift)
/// & 15)` for the shirt (`shift` 4) or pants (`shift` 0) half.
pub fn read_gameplay_color(client: &CvarRegistry, shift: i32) -> String {
    let name = gameplay_color_cvar(client);
    let value = native_atoi(&client.variable_string(name));
    ((value >> shift) & 15).min(13).to_string()
}

/// Netquake packed-color write (`gameplay.ts`): merges a "0".."13"
/// choice into one half of the packed cvar, rejecting unknown
/// choices like the TS `RangeError`.
pub fn write_gameplay_color(client: &mut CvarRegistry, value: &str, shift: i32) -> Result<(), String> {
    if !GAMEPLAY_COLOR_CHOICES.iter().any(|(id, _)| *id == value) {
        return Err("Unknown Quake color".to_string());
    }
    let name = gameplay_color_cvar(client);
    let previous = native_atoi(&client.variable_string(name));
    let number: i32 = value.parse().unwrap_or(0);
    let _ = client.set(name, &((previous & !(15 << shift)) | (number << shift)).to_string());
    Ok(())
}

/// `bindGameplaySettings` (`settings/gameplay.ts`): the dialect-aware
/// gameplay rows. Cvar rows appear only when the owner registers the
/// name; the netquake shirt/pants rows use [`read_gameplay_color`] /
/// [`write_gameplay_color`].
pub fn bind_gameplay_settings(source: &GameplaySettingsSource<'_>) -> Vec<SettingBinding> {
    let client = source.client_registry();
    let mut settings = Vec::new();
    for (name, label) in [
        ("sv_autosave", "Autosave on level load"),
        ("cg_drawGun", "Draw weapon"),
        ("cg_simpleItems", "Simple items"),
        ("cg_marks", "Wall marks"),
        ("cg_drawCrosshairNames", "Target names"),
    ] {
        let registry = if name == "sv_autosave" { source.cvars } else { client };
        if registry.get(name).is_some() {
            settings.push(SettingBinding::toggle(
                SettingBinding::cvar_id(name),
                label,
                SettingCategory::Accessibility,
                None,
            ));
        }
    }
    if let Some(auto_switch) = autoswitch_cvar(client.dialect) {
        if client.get(auto_switch).is_some() {
            if auto_switch == "qts_weapon_autoswitch"
                && source.weapon_pickup_policy != WeaponPickupPolicy::Shared
            {
                settings.push(SettingBinding::button(
                    "ui:gameplay:source-weapon-switching",
                    "This game controls weapon pickup switching",
                    SettingCategory::Input,
                    Some("Weapons".to_string()),
                ));
            } else if client.dialect == CommandDialect::Q3 {
                settings.push(SettingBinding::toggle(
                    SettingBinding::cvar_id(auto_switch),
                    "Switch to picked-up weapons",
                    SettingCategory::Input,
                    Some("Weapons".to_string()),
                ));
            } else {
                settings.push(SettingBinding::choice(
                    SettingBinding::cvar_id(auto_switch),
                    "Switch to picked-up weapons",
                    SettingCategory::Input,
                    Some("Weapons".to_string()),
                ));
            }
        }
    }
    let player_name = if client.dialect == CommandDialect::Q1Netquake && client.get("name").is_none() {
        "_cl_name"
    } else {
        "name"
    };
    let identity: Vec<(&str, &str)> = match client.dialect {
        CommandDialect::Q3 => vec![
            (player_name, "Player name"),
            ("model", "Player model / skin"),
            ("headmodel", "Head model / skin"),
        ],
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => vec![
            (player_name, "Player name"),
            ("skin", "Player skin (model/skin)"),
        ],
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => vec![(player_name, "Player name")],
    };
    let maximum_length = if client.dialect == CommandDialect::Q1Netquake { 15 } else { 63 };
    for (name, label) in identity {
        if client.get(name).is_some() {
            settings.push(SettingBinding::text_entry(
                SettingBinding::cvar_id(name),
                label,
                SettingCategory::Network,
                None,
                maximum_length,
            ));
        }
    }
    match client.dialect {
        CommandDialect::Q1Netquake => {
            let name = gameplay_color_cvar(client);
            if client.get(name).is_some() {
                settings.push(SettingBinding::choice(
                    "ui:gameplay:shirt-color",
                    "Shirt color",
                    SettingCategory::Network,
                    None,
                ));
                settings.push(SettingBinding::choice(
                    "ui:gameplay:pants-color",
                    "Pants color",
                    SettingCategory::Network,
                    None,
                ));
            }
        }
        CommandDialect::Q1Quakeworld => {
            for (name, label) in [("topcolor", "Shirt color"), ("bottomcolor", "Pants color")] {
                if client.get(name).is_some() {
                    settings.push(SettingBinding::choice(
                        SettingBinding::cvar_id(name),
                        label,
                        SettingCategory::Network,
                        None,
                    ));
                }
            }
        }
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => {
            if client.get("hand").is_some() {
                settings.push(SettingBinding::choice(
                    SettingBinding::cvar_id("hand"),
                    "Weapon hand",
                    SettingCategory::Network,
                    None,
                ));
            }
            if client.get("fov").is_some() {
                settings.push(SettingBinding::slider(
                    SettingBinding::cvar_id("fov"),
                    "Field of view",
                    SettingCategory::Video,
                    None,
                    1.0,
                    160.0,
                    1.0,
                ));
            }
        }
        CommandDialect::Q3 => {}
    }
    settings
}

/// `resetGameplaySettings` (`settings/gameplay.ts`): restore every
/// gameplay cvar to its recorded reset value. `client` is
/// `source.client ?? source.cvars`; missing names are skipped. The
/// source-weapon-switching button has no cvar and is skipped, as in
/// `binding.id.replace("ui:settings:", "")` missing it.
pub fn reset_gameplay_settings(
    cvars: &mut CvarRegistry,
    mut client: Option<&mut CvarRegistry>,
    weapon_pickup_policy: WeaponPickupPolicy,
) {
    let client_ref: &CvarRegistry = match client.as_deref() {
        Some(client) => client,
        None => &*cvars,
    };
    let source = GameplaySettingsSource {
        cvars: &*cvars,
        client: Some(client_ref),
        weapon_pickup_policy,
    };
    let bindings = bind_gameplay_settings(&source);
    let mut plan: Vec<(bool, String, String)> = Vec::new();
    for binding in &bindings {
        let name = if binding.id == "ui:gameplay:shirt-color" || binding.id == "ui:gameplay:pants-color" {
            gameplay_color_cvar(client_ref).to_string()
        } else {
            binding.id.strip_prefix("ui:settings:").unwrap_or(&binding.id).to_string()
        };
        let use_cvars = name == "sv_autosave";
        let registry = if use_cvars { &*cvars } else { client_ref };
        if let Some(read) = registry.get(&name) {
            plan.push((use_cvars, name, read.reset_value));
        }
    }
    for (use_cvars, name, reset_value) in plan {
        let target: &mut CvarRegistry = match client.as_deref_mut() {
            Some(target) if !use_cvars => target,
            _ => cvars,
        };
        let _ = target.set(&name, &reset_value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("app-ui-settings");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(dialect, ctx)
    }

    #[test]
    fn category_ids_labels_and_pages() {
        assert_eq!(SettingCategory::Display.label(), "Display");
        assert_eq!(SettingCategory::Video.label(), "Graphics");
        assert_eq!(
            category_menu_id(SettingCategory::Display),
            "menu:settings:display:0"
        );
        assert_eq!(group_slug("Player assignment"), "player-assignment");
        assert_eq!(group_slug("  MIDI "), "midi");
        assert_eq!(
            group_menu_id(SettingCategory::Input, "Mouse"),
            "menu:settings:input:mouse"
        );
        assert_eq!(group_sort_key("Mouse"), 0);
        assert_eq!(group_sort_key("Music"), 8);
        assert_eq!(group_sort_key("Unknown group"), 9);
    }

    #[test]
    fn pages_group_and_skip_empty_categories() {
        let bindings = vec![
            SettingBinding::slider(
                "ui:input:sensitivity",
                "Sensitive",
                SettingCategory::Input,
                Some("Mouse".to_string()),
                0.1,
                20.0,
                0.1,
            ),
            SettingBinding::toggle(
                "ui:input:always-run",
                "Always run",
                SettingCategory::Input,
                Some("Movement".to_string()),
            ),
            SettingBinding::toggle("ui:video:vsync", "VSync", SettingCategory::Display, None),
        ];
        let pages = plan_settings_pages(&bindings);
        assert_eq!(
            pages
                .iter()
                .map(|page| page.menu_id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "menu:settings:display:0",
                "menu:settings:input:mouse",
                "menu:settings:input:movement",
                "menu:settings:input:0"
            ]
        );
        assert_eq!(pages[0].scroll_content_height(), 28);
        assert_eq!(pages[1].title, "Mouse");
        let root = settings_root_entries(&bindings);
        assert_eq!(
            root,
            vec![
                (
                    "ui:settings:category:display".to_string(),
                    "Display".to_string(),
                    "menu:settings:display:0".to_string()
                ),
                (
                    "ui:settings:category:input".to_string(),
                    "Controls".to_string(),
                    "menu:settings:input:0".to_string()
                ),
            ]
        );
        assert!(settings_root_entries(&[]).is_empty());
    }

    #[test]
    fn cvar_toggle_and_slider_roundtrip() {
        let mut reg = registry(CommandDialect::Q3);
        reg.register("r_gamma", "1", CvarFlag::Archive.as_u32());
        assert_eq!(cvar_read(&reg, "r_gamma").unwrap(), "1");
        assert!(cvar_editable(&reg, "r_gamma"));
        cvar_toggle_write(&mut reg, "r_gamma", false).unwrap();
        assert_eq!(cvar_read(&reg, "r_gamma").unwrap(), "0");
        assert!(!cvar_toggle_read(&reg, "r_gamma").unwrap());
        cvar_slider_write(&mut reg, "r_gamma", 1.5, 0.5, 3.0).unwrap();
        assert_eq!(cvar_slider_read(&reg, "r_gamma").unwrap(), 1.5);
        cvar_slider_write(&mut reg, "r_gamma", 99.0, 0.5, 3.0).unwrap();
        assert_eq!(cvar_slider_read(&reg, "r_gamma").unwrap(), 3.0);
        assert!(cvar_toggle_write(&mut reg, "missing", true).is_err());
    }

    #[test]
    fn cvar_readonly_blocks_edit() {
        let mut reg = registry(CommandDialect::Q3);
        reg.register("sv_gravity", "800", CvarFlag::ReadOnly.as_u32());
        assert!(!cvar_editable(&reg, "sv_gravity"));
        let mut q2 = registry(CommandDialect::Q2Classic);
        q2.register("sv_noset", "1", Q2CvarFlag::NoSet as u32);
        assert!(!cvar_editable(&q2, "sv_noset"));
        q2.register("sv_set", "1", 0);
        assert!(cvar_editable(&q2, "sv_set"));
    }

    #[test]
    fn cvar_choice_rejects_unknown() {
        let mut reg = registry(CommandDialect::Q3);
        reg.register("r_override_textures", "0", CvarFlag::Archive.as_u32());
        let choices = [
            ("0", "Disabled"),
            ("1", "Replace classic"),
            ("2", "Replace all"),
        ];
        cvar_choice_write(&mut reg, "r_override_textures", "2", &choices).unwrap();
        assert_eq!(cvar_read(&reg, "r_override_textures").unwrap(), "2");
        assert_eq!(
            cvar_choice_write(&mut reg, "r_override_textures", "bogus", &choices).unwrap_err(),
            "Unknown cvar setting choice"
        );
    }

    #[test]
    fn text_draft_submit_and_cancel() {
        let mut reg = registry(CommandDialect::Q3);
        reg.register("r_texture_formats", "default", CvarFlag::Archive.as_u32());
        let mut draft = TextDraft::new();
        draft.write_draft("jpg".to_string());
        assert!(draft.is_dirty());
        assert_eq!(draft.read(&reg, "r_texture_formats").unwrap(), "jpg");
        draft.submit(&mut reg, "r_texture_formats").unwrap();
        assert_eq!(cvar_read(&reg, "r_texture_formats").unwrap(), "jpg");
        assert!(!draft.is_dirty());
        draft.write_draft("png".to_string());
        draft.cancel();
        assert_eq!(draft.read(&reg, "r_texture_formats").unwrap(), "jpg");
    }

    #[test]
    fn binding_table_shapes() {
        let input = input_settings_bindings();
        assert!(input
            .iter()
            .any(|binding| binding.id == "ui:input:sensitivity"));
        assert!(input
            .iter()
            .any(|binding| binding.group.as_deref() == Some("Movement")));
        let audio = audio_settings_bindings();
        assert_eq!(audio.len(), 2);
        let accessibility = accessibility_bindings();
        assert_eq!(accessibility.len(), 11);
        let images = image_settings_bindings();
        assert_eq!(images.len(), 8);
        assert_eq!(effects_volume_binding().id, "ui:audio:effects");
        assert_eq!(renderer_choice_binding().id, "ui:video:renderer");
    }

    #[test]
    fn image_mask_bits() {
        assert!(mask_has(1, 0));
        assert!(!mask_has(1, 1));
        assert_eq!(mask_with(0, 2, true), 4);
        assert_eq!(mask_with(31, 0, false), 30);
        assert!(!mask_has(30, 0));
    }
}

// ---------------------------------------------------------------------------
// Menu catalog IO (`menuCatalogs` in `app/bootstrap/ui.ts` +
// `createMenuLocalizer` in `ui/common/localization.ts`, over the
// [`crate::localization::MenuCatalogs`] kernel): per-language string
// maps with atomic file IO and the english/literal fallback.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Menu catalog store: the live `menuCatalogs` map behind the
/// [`NativeUiController`] localizer (TS `menuCatalogs` global + the
/// `localize` closure in `ApplicationSeatUi`). The store owns the maps;
/// file IO reads/writes one `<language>.json` object per language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuCatalogStore {
    catalogs: HashMap<String, HashMap<String, String>>,
}

impl MenuCatalogStore {
    /// Open an empty store (english-only until catalogs register).
    pub fn new() -> Self {
        Self::default()
    }

    /// Registered languages.
    pub fn languages(&self) -> Vec<String> {
        let mut languages: Vec<String> = self.catalogs.keys().cloned().collect();
        languages.sort();
        languages
    }

    /// One catalog, if registered.
    pub fn catalog(&self, language: &str) -> Option<&HashMap<String, String>> {
        self.catalogs.get(language)
    }

    /// Register (or replace) one language catalog.
    pub fn register(&mut self, language: String, entries: HashMap<String, String>) {
        self.catalogs.insert(language, entries);
    }

    /// `createMenuLocalizer` in `localization.ts`: english returns the
    /// literal, unknown languages and missing strings fall back to the
    /// source literal.
    pub fn localize(&self, language: &str, text: &str) -> String {
        if language == "english" {
            return text.to_string();
        }
        self.catalogs
            .get(language)
            .and_then(|catalog| catalog.get(text))
            .cloned()
            .unwrap_or_else(|| text.to_string())
    }

    /// Catalog file name for a language (`<language>.json`).
    pub fn file_name(language: &str) -> String {
        format!("{language}.json")
    }

    /// Load every `<language>.json` object under `dir`; returns the
    /// number of languages registered. Missing files are ignored; a
    /// malformed file fails closed with its path in the message.
    pub fn load_from_dir(&mut self, dir: &str) -> Result<usize, String> {
        let dir = std::path::Path::new(dir);
        let mut loaded = 0;
        let entries = std::fs::read_dir(dir).map_err(|error| format!("Menu catalog read failed: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Menu catalog read failed: {error}"))?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(language) = name.strip_suffix(".json") else {
                continue;
            };
            if language.is_empty() {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("Menu catalog read failed: {error}"))?;
            let catalog = parse_menu_catalog_json(&text)
                .map_err(|detail| format!("Menu catalog parse failed for {}: {detail}", path.display()))?;
            self.catalogs.insert(language.to_string(), catalog);
            loaded += 1;
        }
        Ok(loaded)
    }

    /// Save every registered catalog under `dir` as `<language>.json`
    /// (atomic temp-file + rename, like the capture drain). Creates the
    /// directory when missing.
    pub fn save_to_dir(&self, dir: &str) -> Result<(), String> {
        let dir = std::path::Path::new(dir);
        std::fs::create_dir_all(dir).map_err(|error| format!("Menu catalog write failed: {error}"))?;
        for (language, entries) in &self.catalogs {
            let text = menu_catalog_json(entries);
            let target = dir.join(Self::file_name(language));
            write_menu_catalog_file(&target, &text)?;
        }
        Ok(())
    }
}

/// Serialize one catalog as a sorted JSON string object.
pub fn menu_catalog_json(entries: &HashMap<String, String>) -> String {
    let mut keys: Vec<&String> = entries.keys().collect();
    keys.sort();
    let mut out = String::from("{");
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(key));
        out.push(':');
        out.push_str(&json_string(&entries[*key]));
    }
    out.push('}');
    out
}

/// Parse one catalog JSON string object.
pub fn parse_menu_catalog_json(text: &str) -> Result<HashMap<String, String>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    let object = value.as_object().ok_or_else(|| "menu catalog must be a JSON object".to_string())?;
    let mut catalog = HashMap::new();
    for (key, entry) in object {
        let Some(entry) = entry.as_str() else {
            return Err(format!("menu catalog entry {key} must be a string"));
        };
        catalog.insert(key.clone(), entry.to_string());
    }
    Ok(catalog)
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn write_menu_catalog_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    let mut temp = path.to_path_buf();
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "catalog.tmp".to_string());
    temp.set_file_name(format!(".{name}.tmp"));
    std::fs::write(&temp, text).map_err(|error| format!("Menu catalog write failed: {error}"))?;
    std::fs::rename(&temp, path).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("Menu catalog write failed: {error}")
    })
}

// ---------------------------------------------------------------------------
// Live settings registration (`registerSettingsMenus` over
// `NativeUiController` in `ui/common/controller.ts`): page-plan ->
// menu-definition conversion owned by the settings planner; the host
// slice delegates here so the controller wiring and the plan share one
// implementation.
// ---------------------------------------------------------------------------

/// Navigation action for settings buttons: `openmenu <id>` and
/// `closemenu` are the generated-menu script tasks the host maps to
/// [`crate::ui_controller::NativeUiController::open_menu`]/`close_menu`.
pub const SETTINGS_OPEN_ACTION_PREFIX: &str = "openmenu ";
/// Close action for generated settings Back buttons (see
/// [`SETTINGS_OPEN_ACTION_PREFIX`]).
pub const SETTINGS_CLOSE_ACTION: &str = "closemenu";
/// Reset-confirm apply action (`reset.apply()` in TS, host-side).
pub const SETTINGS_RESET_APPLY_ACTION: &str = "settings:reset-apply";

/// `SettingBinding` kind → parsed item type (`settingControl` in
/// `settings/index.ts`): toggle is a checkbox, slider a slider, choice a
/// combo, text-entry an edit field, button a button.
pub fn setting_item_type(kind: SettingKind) -> i32 {
    match kind {
        SettingKind::Toggle => 3,
        SettingKind::Slider => 10,
        SettingKind::Choice => 5,
        SettingKind::TextEntry => 4,
        SettingKind::Button => 1,
    }
}

/// Cvar name for a `bindCvarSetting` control id (`ui:settings:<name>`),
/// or `None` for non-cvar controls.
pub fn cvar_name_for_control(id: &str) -> Option<&str> {
    id.strip_prefix("ui:settings:")
}

/// Build one settings item at `row` (`settingControl` in `settings/index.ts`
/// over the parsed definitions): kind-aware item type, slider bounds and
/// text-entry length carried on the edit definition. Cvar controls are
/// disabled when `registry` reports them non-editable (`bindCvarSetting`
/// `enabled` gate).
pub fn setting_item(
    binding: &SettingBinding,
    row: usize,
    registry: Option<&CvarRegistry>,
) -> crate::ui_legacy::UiItemDefinition {
    use crate::ui_legacy::{UiEditFieldDefinition, UiItemDefinition, UiRect, UiWindowFlag};
    let item_type = setting_item_type(binding.kind);
    let enabled = match registry {
        Some(registry) => match cvar_name_for_control(&binding.id) {
            Some(name) => cvar_editable(registry, name),
            None => true,
        },
        None => true,
    };
    let edit = match binding.kind {
        SettingKind::Slider => Some(UiEditFieldDefinition {
            minimum: binding.minimum,
            maximum: binding.maximum,
            default_value: binding.minimum,
            range: binding.maximum - binding.minimum,
            max_chars: 0,
            max_paint_chars: 0,
            paint_offset: 0.0,
        }),
        SettingKind::TextEntry => Some(UiEditFieldDefinition {
            max_chars: binding.maximum_length as i32,
            ..UiEditFieldDefinition::default()
        }),
        _ => None,
    };
    UiItemDefinition {
        name: Some(binding.id.clone()),
        text: Some(binding.label.clone()),
        item_type,
        rect: UiRect { x: 64.0, y: 92.0 + row as f64 * 28.0, width: 496.0, height: 28.0 },
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        edit,
        ..UiItemDefinition::default()
    }
}

/// Category-hub group button (`ui:settings:group:<category>:<slug>` in
/// `registerSettingsMenus`): opens the group page.
pub fn group_nav_item(category: SettingCategory, group: &str, row: usize) -> crate::ui_legacy::UiItemDefinition {
    use crate::ui_legacy::{UiItemDefinition, UiRect, UiWindowFlag};
    UiItemDefinition {
        name: Some(format!("ui:settings:group:{}:{}", category.id(), group_slug(group))),
        text: Some(group.to_string()),
        item_type: 1,
        rect: UiRect { x: 64.0, y: 92.0 + row as f64 * 28.0, width: 496.0, height: 28.0 },
        flags: UiWindowFlag::Visible.value(),
        action: Some(format!("{SETTINGS_OPEN_ACTION_PREFIX}{}", group_menu_id(category, group))),
        ..UiItemDefinition::default()
    }
}

/// Settings `Back` button (`ui:settings:back` in `registerSettingsMenus`):
/// closes the current menu.
pub fn settings_back_item() -> crate::ui_legacy::UiItemDefinition {
    use crate::ui_legacy::{UiItemDefinition, UiRect, UiWindowFlag};
    UiItemDefinition {
        name: Some("ui:settings:back".to_string()),
        text: Some("Back".to_string()),
        item_type: 1,
        rect: UiRect { x: 64.0, y: 92.0 + 11.0 * 28.0, width: 512.0, height: 28.0 },
        flags: UiWindowFlag::Visible.value(),
        action: Some(SETTINGS_CLOSE_ACTION.to_string()),
        ..UiItemDefinition::default()
    }
}

/// Build the `UiMenuDefinition` for one planned settings page (the
/// page-plan -> definition conversion `registerSettingsMenus` drives):
/// category-hub group navigation first, then the page bindings, then
/// `Back`.
pub fn settings_page_menu_definition(
    page: &SettingsPage,
) -> crate::ui_legacy::UiMenuDefinition {
    settings_page_menu_definition_with_registry(page, None)
}

/// Build the `UiMenuDefinition` for one planned settings page with an
/// optional cvar registry driving the `enabled` gate (see [`setting_item`]).
pub fn settings_page_menu_definition_with_registry(
    page: &SettingsPage,
    registry: Option<&CvarRegistry>,
) -> crate::ui_legacy::UiMenuDefinition {
    use crate::ui_legacy::{UiItemDefinition, UiRect};
    let mut items: Vec<UiItemDefinition> = Vec::new();
    for (index, group) in page.group_links.iter().enumerate() {
        let category = SettingCategory::all()
            .into_iter()
            .find(|category| page.menu_id == category_menu_id(*category));
        match category {
            Some(category) => items.push(group_nav_item(category, group, index)),
            None => {
                // Hub page outside the known categories cannot recover its
                // category; the binding rows still render.
            }
        }
    }
    let offset = items.len();
    for (index, binding) in page.bindings.iter().enumerate() {
        items.push(setting_item(binding, offset + index, registry));
    }
    items.push(settings_back_item());
    crate::ui_legacy::UiMenuDefinition {
        name: Some(page.title.clone()),
        full_screen: false,
        rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
        items,
        ..crate::ui_legacy::UiMenuDefinition::default()
    }
}

/// Options for the full `registerSettingsMenus` registration (`llm` and
/// `reset` in `settings/index.ts`): the LLM menu id (`LLM options` entry),
/// the reset-confirm label, and the optional cvar registry driving the
/// `enabled` gate.
#[derive(Clone, Default)]
pub struct SettingsRegistrationOptions<'a> {
    pub llm_root: Option<&'a str>,
    pub reset_label: Option<&'a str>,
    pub cvars: Option<&'a CvarRegistry>,
}

/// Register every planned settings page plus the `Options` root menu on
/// a live [`crate::ui_controller::NativeUiController`]
/// (`registerSettingsMenus` in TS). Returns the registered menu ids
/// (pages first, root last).
pub fn register_settings_pages_on_controller(
    controller: &mut crate::ui_controller::NativeUiController,
    bindings: &[SettingBinding],
) -> Result<Vec<String>, String> {
    register_settings_pages_with_options(controller, bindings, &SettingsRegistrationOptions::default())
}

/// Register every planned settings page plus the `Options` root menu with
/// the LLM/reset entries (`registerSettingsMenus` in TS): root holds the
/// category entries, `LLM options`, the reset entry, and `Back`; the reset
/// label also registers the `menu:settings:reset-confirm` pair
/// (`Keep current settings` / `Restore defaults`). Returns the registered
/// menu ids (pages first, reset-confirm, root last).
pub fn register_settings_pages_with_options(
    controller: &mut crate::ui_controller::NativeUiController,
    bindings: &[SettingBinding],
    options: &SettingsRegistrationOptions<'_>,
) -> Result<Vec<String>, String> {
    use crate::ui_legacy::{UiItemDefinition, UiMenuDefinition, UiRect, UiWindowFlag};
    let pages = plan_settings_pages(bindings);
    let mut ids = Vec::new();
    for page in &pages {
        controller.register_menu(
            &page.menu_id,
            settings_page_menu_definition_with_registry(page, options.cvars),
        )?;
        ids.push(page.menu_id.clone());
    }
    if let Some(label) = options.reset_label {
        controller.register_menu(
            SETTINGS_RESET_CONFIRM_MENU,
            UiMenuDefinition {
                name: Some(label.to_string()),
                full_screen: false,
                rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
                items: vec![
                    UiItemDefinition {
                        name: Some("ui:settings:keep".to_string()),
                        text: Some("Keep current settings".to_string()),
                        item_type: 1,
                        rect: UiRect { x: 64.0, y: 92.0 + 3.0 * 28.0, width: 512.0, height: 28.0 },
                        flags: UiWindowFlag::Visible.value(),
                        action: Some(SETTINGS_CLOSE_ACTION.to_string()),
                        ..UiItemDefinition::default()
                    },
                    UiItemDefinition {
                        name: Some("ui:settings:reset-apply".to_string()),
                        text: Some("Restore defaults".to_string()),
                        item_type: 1,
                        rect: UiRect { x: 64.0, y: 92.0 + 5.0 * 28.0, width: 512.0, height: 28.0 },
                        flags: UiWindowFlag::Visible.value(),
                        action: Some(SETTINGS_RESET_APPLY_ACTION.to_string()),
                        ..UiItemDefinition::default()
                    },
                ],
                ..UiMenuDefinition::default()
            },
        )?;
        ids.push(SETTINGS_RESET_CONFIRM_MENU.to_string());
    }
    let mut root_items = settings_root_entries(bindings)
        .iter()
        .enumerate()
        .map(|(index, (control_id, label, menu_id))| UiItemDefinition {
            name: Some(control_id.clone()),
            text: Some(label.clone()),
            item_type: 1,
            rect: UiRect {
                x: 64.0,
                y: 92.0 + index as f64 * 28.0,
                width: 512.0,
                height: 28.0,
            },
            flags: UiWindowFlag::Visible.value(),
            action: Some(format!("{SETTINGS_OPEN_ACTION_PREFIX}{menu_id}")),
            ..UiItemDefinition::default()
        })
        .collect::<Vec<_>>();
    let mut next_row = root_items.len();
    if let Some(llm_root) = options.llm_root {
        root_items.push(UiItemDefinition {
            name: Some("ui:settings:llm".to_string()),
            text: Some("LLM options".to_string()),
            item_type: 1,
            rect: UiRect { x: 64.0, y: 92.0 + next_row as f64 * 28.0, width: 512.0, height: 28.0 },
            flags: UiWindowFlag::Visible.value(),
            action: Some(format!("{SETTINGS_OPEN_ACTION_PREFIX}{llm_root}")),
            ..UiItemDefinition::default()
        });
        next_row += 1;
    }
    if let Some(label) = options.reset_label {
        root_items.push(UiItemDefinition {
            name: Some("ui:settings:reset".to_string()),
            text: Some(label.to_string()),
            item_type: 1,
            rect: UiRect { x: 64.0, y: 92.0 + next_row as f64 * 28.0, width: 512.0, height: 28.0 },
            flags: UiWindowFlag::Visible.value(),
            action: Some(format!("{SETTINGS_OPEN_ACTION_PREFIX}{SETTINGS_RESET_CONFIRM_MENU}")),
            ..UiItemDefinition::default()
        });
    }
    root_items.push(settings_back_item());
    controller.register_menu(
        SETTINGS_ROOT_MENU,
        UiMenuDefinition {
            name: Some("Options".to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items: root_items,
            ..UiMenuDefinition::default()
        },
    )?;
    ids.push(SETTINGS_ROOT_MENU.to_string());
    Ok(ids)
}

// ---------------------------------------------------------------------------
// Gyro menu registration (`gyro.ts` `registerGyroSettingsMenu`).
// ---------------------------------------------------------------------------

/// Gyro menu title (TS default `title = "Gyro controls"`).
pub const GYRO_MENU_TITLE: &str = "Gyro controls";

/// Register the gyro settings menu on a live `NativeUiController`
/// (`registerGyroSettingsMenu` in `gyro.ts`). The host supplies the live
/// device/capability/busy/message/tuning/calibration via [`crate::settings_hosts::SettingsHost`].
/// Returns the registered root id.
pub fn register_gyro_settings_menu(
    controller: &mut crate::ui_controller::NativeUiController,
    host: &mut dyn crate::settings_hosts::SettingsHost,
) -> Result<String, String> {
    crate::settings_hosts::register_gyro_settings_menu(controller, host, GYRO_MENU_TITLE)
}

/// Register the gyro menu with a custom title (TS `registerGyroSettingsMenu(controller, settings, title)`).
pub fn register_gyro_settings_menu_with_title(
    controller: &mut crate::ui_controller::NativeUiController,
    host: &mut dyn crate::settings_hosts::SettingsHost,
    title: &str,
) -> Result<String, String> {
    crate::settings_hosts::register_gyro_settings_menu(controller, host, title)
}

/// Calibration status line (`gyro.ts` `status`):
/// `Keep still: <percent>%` while calibrating, `Calibration complete.` when ready,
/// otherwise the device/capability text.
pub fn gyro_calibration_status(
    device_present: bool,
    capable: bool,
    calibration: &crate::settings_hosts::GyroCalibration,
) -> String {
    if !device_present {
        return "No controller connected.".to_string();
    }
    if !capable {
        return "This controller has no gyroscope.".to_string();
    }
    match calibration {
        crate::settings_hosts::GyroCalibration::Calibrating { progress, .. } => {
            format!("Keep still: {}%", (progress * 100.0).round() as i64)
        }
        crate::settings_hosts::GyroCalibration::Ready => "Calibration complete.".to_string(),
        crate::settings_hosts::GyroCalibration::Idle => "Place the controller on a steady surface.".to_string(),
    }
}

/// Gyro sensitivity slider bounds (`gyro.ts` `yawSensitivity`/`pitchSensitivity` 0..10 step 0.1).
pub const GYRO_SENSITIVITY_MIN: f64 = 0.0;
pub const GYRO_SENSITIVITY_MAX: f64 = 10.0;
pub const GYRO_SENSITIVITY_STEP: f64 = 0.1;

/// Input-routing bindings (`input-routing.ts` `bindInputRoutingSettings`):
/// keyboard/player, controller-player, and controller-device choices in the
/// `Player assignment` group. Live routing/devices stay behind the host; this
/// is the binding table the settings planner pages.
pub fn input_routing_bindings() -> Vec<SettingBinding> {
    vec![
        SettingBinding::choice(
            "ui:input:keyboard-player",
            "Keyboard and mouse player",
            SettingCategory::Input,
            Some("Player assignment".to_string()),
        ),
        SettingBinding::choice(
            "ui:input:controller-player",
            "Assign controller to",
            SettingCategory::Input,
            Some("Player assignment".to_string()),
        ),
        SettingBinding::choice(
            "ui:input:controller-device",
            "Controller device",
            SettingCategory::Input,
            Some("Player assignment".to_string()),
        ),
    ]
}

/// Services binding ids (`services.ts`): effect/renderer/video tables are already
/// split into helpers; this is the combined id list for the settings root hub.
pub fn service_binding_ids() -> Vec<String> {
    crate::settings_hosts::service_binding_ids()
}

/// Register every settings sub-menu behind [`crate::settings_hosts::SettingsHost`]
/// on a live `NativeUiController` (`local-lobby`, `ranking-account`, `rotation`,
/// `server`, `llm`). Returns the registered ids.
pub fn register_all_settings_menus(
    controller: &mut crate::ui_controller::NativeUiController,
    host: &mut dyn crate::settings_hosts::SettingsHost,
) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    ids.push(crate::settings_hosts::register_local_lobby_menu(controller, host)?);
    ids.push(crate::settings_hosts::register_ranking_account_menu(controller, host)?);
    ids.extend(crate::settings_hosts::register_server_settings_menus(controller, host)?);
    ids.extend(crate::settings_hosts::register_llm_settings_menus(controller, host)?);
    // Gyro is registered separately in TS (`ui.ts`/`startup-menu.ts`); include it here
    // so the host slice can register everything in one call.
    ids.push(crate::settings_hosts::register_gyro_settings_menu(
        controller,
        host,
        GYRO_MENU_TITLE,
    )?);
    Ok(ids)
}
