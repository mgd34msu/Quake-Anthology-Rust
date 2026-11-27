// NEEDS-LIB-REGISTRATION: pub mod app_rerelease_presentation; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease presentation live layer.
//! Port of `src/app/bootstrap/rerelease-presentation.ts`
//! (`ApplicationRereleasePresentation`, `RereleasePresentationSeat`,
//! `RereleaseSkyView`, `q2PlayerNameTokens`).
//!
//! This module owns client configstring-adjacent interpolation only:
//! per-seat fog transitions, item visibility, player-name resolution,
//! story and localized prints, and shared/per-seat sky views. Source
//! game callbacks own story changes and application actions; the asset
//! provider, mounted catalog bytes, language cvars, and the 2D layout
//! calls stay host-bound behind [`RereleaseAssets`],
//! [`RereleaseLocalizer`], [`RereleaseLanguageSettings`], and
//! [`RereleaseStoryDraw`]. Fog interpolation reuses
//! `quake_content::q2_fog::RereleaseFog`; sky face order reuses
//! `crate::q1_client_metadata::SKY_FACE_SUFFIXES`; seat language
//! validation reuses `crate::seat_language`. The async TS `prepare` /
//! `localize` / `catalog` entries are synchronous here: the host
//! localizer performs the catalog lookup (`LocalizationCatalog` +
//! `q2LocalizedText`) while this module adds player-name expansion and
//! catalog-cache invalidation.

use std::collections::{HashMap, HashSet};

use quake_content::q2_fog::Q2FogState as ContentFogState;
use quake_content::q2_fog::RereleaseFog as ContentRereleaseFog;
use quake_contracts::content::GameFamily;
use quake_contracts::identity::{ActorId, SeatId};
use quake_contracts::math::Vec3;
use quake_contracts::render::{RendererImage, SceneFog};
use quake_contracts::session::{
    ContentId, Q2FogState as PresentationFog, SimulationPresentation, SimulationPresentationEvent,
};
use quake_foundation::{EventCursor, EventRing};

use crate::q1_client_metadata::SKY_FACE_SUFFIXES;

/// Pending-ring capacity (`new EventRing(8192)` in TS).
pub const PENDING_CAPACITY: usize = 8192;
/// Prints-ring capacity (`new EventRing(8192)` in TS).
pub const PRINTS_CAPACITY: usize = 8192;
/// Language binding id (`"ui:language:selection"` in TS).
pub const LANGUAGE_BINDING_ID: &str = "ui:language:selection";
/// Language binding label (`"Language"` in TS).
pub const LANGUAGE_BINDING_LABEL: &str = "Language";
/// Language binding category (`"language"` in TS).
pub const LANGUAGE_BINDING_CATEGORY: &str = "language";

/// Seat language cvars (`SettingCvars` in TS: `readSeatLanguage` /
/// `writeSeatLanguage` in `src/ui/settings/language.ts`). Implementations
/// wrap `crate::seat_language::read_seat_language` /
/// `crate::seat_language::write_seat_language` over the settings
/// registry.
pub trait RereleaseLanguageSettings {
    /// Read the seat language (`readSeatLanguage`).
    fn read_seat_language(&self, seat_index: usize) -> String;
    /// Write the seat language (`writeSeatLanguage`).
    fn write_seat_language(&mut self, seat_index: usize, language: &str) -> Result<(), String>;
}

/// Mounted content seam behind `ApplicationAssets.provider` in TS:
/// the content family, the localization file list, and the sky
/// texture loads.
pub trait RereleaseAssets {
    /// Content family (`provider.family` in TS).
    fn family(&self, content: &ContentId) -> Result<GameFamily, String>;
    /// Sorted installed languages for a content
    /// (`provider.mounts.listFiles("localization", ".txt")` filtered
    /// to `loc_<name>.txt`, plus `"english"` and the current
    /// selection, in TS `catalog`).
    fn available_localization_languages(&self, content: &ContentId) -> Result<Vec<String>, String>;
    /// Load one sky face (`provider.textures.load` in TS with
    /// `{ family: "q2", wrap: "clamp", mipmap: false, usage: "sky" }`).
    /// `path` is `env/<name><suffix>` in `SKY_FACE_SUFFIXES` order;
    /// `None` is a missing face, replaced by
    /// [`RereleaseAssets::missing_sky_image`] like TS.
    fn load_sky_image(&self, content: &ContentId, path: &str) -> Option<RendererImage>;
    /// Missing-face image (`provider.textures.missing.image` in TS).
    fn missing_sky_image(&self) -> RendererImage;
}

/// Catalog lookup (`catalog.localization` + `q2LocalizedText` in TS).
/// The host resolves `$` keys against the loaded per-seat catalog;
/// this module adds `##P` player-name expansion in `localize_message`.
pub trait RereleaseLocalizer {
    /// Localize one catalog text (`q2LocalizedText`).
    fn localize(&self, seat: &SeatId, content: &ContentId, text: &str, args: &[String]) -> String;
}

/// `Draw2D` + `SeatTextPresentation` seam for `drawStory` in TS.
pub trait RereleaseStoryDraw {
    /// Drawable size (`draw.width` / `draw.height` in TS).
    fn draw_size(&self) -> (f64, f64);
    /// Layout size (`text.layout(options)` width/height in TS).
    fn layout_size(&self, text: &str, scale: f64) -> (f64, f64);
    /// Center-draw story text (`text.draw` in TS with white color and
    /// centered alignment, at the computed origin and width cap).
    fn draw_story_text(&mut self, text: &str, scale: f64, origin: (f64, f64), max_width: f64);
}

/// One viewing seat binding (`RereleasePresentationSeat` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePresentationSeat {
    /// Viewing seat (`seat`).
    pub seat: SeatId,
    /// Viewing actor (`actor`).
    pub actor: ActorId,
    /// Initial language (`language`); defaults to `"english"`.
    pub language: Option<String>,
}

/// Q2 sky view (`RereleaseSkyView` in TS:
/// `NonNullable<WorldViewInput["q2Sky"]>`, the `Q2SkyView` shape).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSkyView {
    /// Faces in `SKY_FACE_SUFFIXES` order.
    pub images: Vec<RendererImage>,
    /// Sky rotation.
    pub rotation: f64,
    /// Whether the sky auto-rotates.
    pub auto_rotate: bool,
    /// Rotation axis.
    pub axis: Vec3,
}

/// View projection for one actor (`view` return in TS:
/// `Pick<WorldViewInput, "q2Fog">` plus `q2Sky`).
#[derive(Clone, Debug)]
pub struct RereleaseView {
    /// Interpolated fog, when the seat received fog.
    pub q2_fog: Option<SceneFog>,
    /// Shared or per-seat sky.
    pub q2_sky: Option<RereleaseSkyView>,
}

/// One language choice (`LanguageChoice` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RereleaseLanguageChoice {
    /// Language id.
    pub id: String,
    /// Display label (capitalized id, as in TS `catalog`).
    pub label: String,
}

/// Language setting binding (`SettingBinding` in TS `languageBinding`).
/// The generic `SettingBinding` descriptor (`crate::app_ui_settings`)
/// stays host-bound; the choice list and current value are the facts
/// the host renders, and [`ApplicationRereleasePresentation::write_language`]
/// applies the write.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseLanguageBinding {
    /// Binding id (`"ui:language:selection"`).
    pub id: String,
    /// Binding label (`"Language"`).
    pub label: String,
    /// Binding category (`"language"`).
    pub category: String,
    /// Installed choices.
    pub choices: Vec<RereleaseLanguageChoice>,
    /// Currently selected language (`read` in TS).
    pub current: String,
}

/// Player name token expansion (`q2PlayerNameTokens` in TS,
/// resolved after localized argument expansion, as in
/// `CL_ParseLocPrint`): `##P<digits>` becomes the slot name, or
/// empty when the slot is unknown.
pub fn q2_player_name_tokens(text: &str, names: &HashMap<i64, String>) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 3 < bytes.len()
            && bytes[i] == b'#'
            && bytes[i + 1] == b'#'
            && bytes[i + 2] == b'P'
            && bytes[i + 3].is_ascii_digit()
        {
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let digits = &text[i + 3..j];
            let replacement = digits
                .parse::<i64>()
                .ok()
                .and_then(|slot| names.get(&slot))
                .map(|name| name.as_bytes())
                .unwrap_or(b"");
            out.extend_from_slice(replacement);
            i = j;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    // Replacement names are valid UTF-8 and untouched bytes are
    // copied verbatim, so the result is always valid UTF-8.
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Reshape a presentation fog value for the content fog kernel
/// (TS `q2FogFromSource` input shape; the kernel still applies the
/// byte fractions and distance truncation).
fn presentation_fog_to_content(value: &PresentationFog) -> ContentFogState {
    ContentFogState {
        density: value.fog.density as f32,
        color: [value.fog.color.x, value.fog.color.y, value.fog.color.z],
        sky_factor: value.fog.sky_factor as f32,
        height_start_color: [
            value.height_fog.start_color.x,
            value.height_fog.start_color.y,
            value.height_fog.start_color.z,
        ],
        height_start_distance: value.height_fog.start_distance,
        height_end_color: [
            value.height_fog.end_color.x,
            value.height_fog.end_color.y,
            value.height_fog.end_color.z,
        ],
        height_end_distance: value.height_fog.end_distance,
        height_falloff: value.height_fog.falloff as f32,
        height_density: value.height_fog.density as f32,
    }
}

/// Sampled fog as the view variant (TS `RereleaseFog.current`
/// returns the Q2 `SceneFog`).
fn content_fog_to_scene(value: &ContentFogState) -> SceneFog {
    SceneFog::Q2 {
        color: Vec3 {
            x: value.color[0],
            y: value.color[1],
            z: value.color[2],
        },
        density: value.density as f64,
        sky_factor: value.sky_factor as f64,
        height: quake_contracts::render::Q2HeightFog {
            start_color: Vec3 {
                x: value.height_start_color[0],
                y: value.height_start_color[1],
                z: value.height_start_color[2],
            },
            start_distance: value.height_start_distance,
            end_color: Vec3 {
                x: value.height_end_color[0],
                y: value.height_end_color[1],
                z: value.height_end_color[2],
            },
            end_distance: value.height_end_distance,
            density: value.height_density as f64,
            falloff: value.height_falloff as f64,
        },
    }
}

/// Capitalized language label (`charAt(0).toUpperCase() + slice(1)`
/// in TS `catalog`).
fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

/// Sky face path (`env/<name><suffix>` in TS `loadSkyImages`).
fn sky_path(name: &str, suffix: &str) -> String {
    format!("env/{name}{suffix}")
}

/// Per-seat sky (`seat.sky` in TS).
#[derive(Clone, Debug)]
struct SeatSky {
    /// Sky source (`content` + `name`).
    source: (ContentId, String),
    /// Sky view.
    view: RereleaseSkyView,
}

/// Per-seat state (`SeatState` in TS).
#[derive(Clone, Debug)]
struct SeatState {
    /// Seat binding (`binding`).
    binding: RereleasePresentationSeat,
    /// Loaded catalog languages (`catalogs`: content to language).
    catalogs: HashMap<ContentId, String>,
    /// Current language (`language`).
    language: String,
    /// Fog transition (`fog`).
    fog: ContentRereleaseFog,
    /// Fog received flag (`fogReceived`).
    fog_received: bool,
    /// Current story text (`story`).
    story: String,
    /// Story source for re-localization (`storySource`).
    story_source: Option<(ContentId, String)>,
    /// Hidden items (`hiddenItems`).
    hidden_items: HashSet<ActorId>,
    /// Per-seat player names (`names`).
    names: HashMap<i64, String>,
    /// Per-seat sky (`sky`).
    sky: Option<SeatSky>,
}

impl SeatState {
    /// Fresh seat (`constructor` / `publishSeats` in TS).
    fn fresh(binding: RereleasePresentationSeat) -> Self {
        let language = binding
            .language
            .clone()
            .unwrap_or_else(|| crate::seat_language::DEFAULT_LANGUAGE.to_string());
        Self {
            binding,
            catalogs: HashMap::new(),
            language,
            fog: ContentRereleaseFog::default(),
            fog_received: false,
            story: String::new(),
            story_source: None,
            hidden_items: HashSet::new(),
            names: HashMap::new(),
            sky: None,
        }
    }
}

/// Retained image-refresh replacement (`prepareImageRefresh` return
/// value in TS: the commit closure).
#[derive(Clone, Debug)]
pub struct RereleaseImageRefresh {
    /// Replacement global sky view.
    global: Option<RereleaseSkyView>,
    /// Replacement per-seat skies, matched by seat + actor on commit.
    seats: Vec<RereleaseSeatSkyRefresh>,
}

/// One per-seat image-refresh entry (`prepareImageRefresh` in TS).
#[derive(Clone, Debug)]
struct RereleaseSeatSkyRefresh {
    /// Seat identity (`value.seat.binding.seat` in TS).
    seat: SeatId,
    /// Actor identity (`value.seat.binding.actor` in TS).
    actor: ActorId,
    /// Sky source, unchanged by the refresh.
    source: Option<(ContentId, String)>,
    /// Replacement sky view, when the seat had a sky.
    view: Option<RereleaseSkyView>,
}

impl RereleaseImageRefresh {
    /// Commit the refresh (the `() => void` closure in TS):
    /// clears the sky cache and swaps in the reloaded views.
    pub fn commit(self, presentation: &mut ApplicationRereleasePresentation) {
        presentation.sky_cache.clear();
        presentation.sky = self.global;
        for entry in self.seats {
            if let Some(seat) = presentation.seats.iter_mut().find(|seat| {
                seat.binding.seat.equals(&entry.seat) && seat.binding.actor.equals(&entry.actor)
            }) {
                seat.sky = match (entry.source, entry.view) {
                    (Some(source), Some(view)) => Some(SeatSky { source, view }),
                    _ => None,
                };
            }
        }
    }
}

/// Rerelease presentation (`ApplicationRereleasePresentation` in TS):
/// client configstrings and interpolation only.
pub struct ApplicationRereleasePresentation {
    /// Per-seat state (`seats`).
    seats: Vec<SeatState>,
    /// Global player names (`names`).
    names: HashMap<i64, String>,
    /// Pending localization inputs (`pending`).
    pending: EventRing<SimulationPresentation>,
    /// Pending cursor (`pendingCursor`).
    pending_cursor: EventCursor,
    /// Ready prints (`prints`).
    prints: EventRing<SimulationPresentation>,
    /// Prints cursor (`printsCursor`).
    prints_cursor: EventCursor,
    /// Sky image cache (`skies`).
    sky_cache: HashMap<(ContentId, String), Vec<RendererImage>>,
    /// Global sky (`sky`).
    sky: Option<RereleaseSkyView>,
    /// Global sky source (`skySource`).
    sky_source: Option<(ContentId, String)>,
    /// Language setting cvars (`languageSettings`).
    language_settings: Option<Box<dyn RereleaseLanguageSettings>>,
}

impl ApplicationRereleasePresentation {
    /// Constructor in TS (`assets` travels as the `prepare` /
    /// `prepare_image_refresh` parameter here; the `languageSettings`
    /// cvars are optional, one per seat).
    pub fn new(
        seats: Vec<RereleasePresentationSeat>,
        language_settings: Option<Box<dyn RereleaseLanguageSettings>>,
    ) -> Self {
        let mut pending = EventRing::new(PENDING_CAPACITY);
        let pending_cursor = pending.open_cursor(false);
        let mut prints = EventRing::new(PRINTS_CAPACITY);
        let prints_cursor = prints.open_cursor(false);
        Self {
            seats: seats.into_iter().map(SeatState::fresh).collect(),
            names: HashMap::new(),
            pending,
            pending_cursor,
            prints,
            prints_cursor,
            sky_cache: HashMap::new(),
            sky: None,
            sky_source: None,
            language_settings,
        }
    }

    /// `publishSeats` in TS: retained seats keep their state, new
    /// seats start fresh.
    pub fn publish_seats(&mut self, bindings: Vec<RereleasePresentationSeat>) {
        let mut old = std::mem::take(&mut self.seats);
        self.seats = bindings
            .into_iter()
            .map(|binding| {
                let retained = old.iter().position(|seat| {
                    seat.binding.seat.equals(&binding.seat)
                        && seat.binding.actor.equals(&binding.actor)
                });
                match retained {
                    Some(index) => old.remove(index),
                    None => SeatState::fresh(binding),
                }
            })
            .collect();
    }

    /// `receive` in TS: userinfo, story, localized prints, and skies
    /// queue for `prepare`; item visibility and fog apply immediately.
    pub fn receive(&mut self, events: &[SimulationPresentation]) {
        for source in events {
            if is_q2_player_userinfo(source) {
                self.pending.admit(source.clone());
            }
            if !is_q2_rerelease(source) {
                continue;
            }
            if let SimulationPresentationEvent::Q2Rerelease { event } = &source.event {
                match event {
                    quake_contracts::session::Q2RereleaseEvent::ItemVisibility {
                        actor,
                        item,
                        visible,
                    } => {
                        for seat in &mut self.seats {
                            if !seat.binding.actor.equals(actor) {
                                continue;
                            }
                            if !recipient_matches(source, &seat.binding.actor) {
                                continue;
                            }
                            seat.hidden_items.remove(item);
                            if !*visible {
                                seat.hidden_items.insert(item.clone());
                            }
                        }
                    }
                    quake_contracts::session::Q2RereleaseEvent::Fog {
                        actor,
                        value,
                        transition_milliseconds,
                    } => {
                        for seat in &mut self.seats {
                            if !seat.binding.actor.equals(actor) {
                                continue;
                            }
                            if !recipient_matches(source, &seat.binding.actor) {
                                continue;
                            }
                            let content = presentation_fog_to_content(value);
                            seat.fog
                                .receive(&content, *transition_milliseconds, source.seconds);
                            seat.fog_received = true;
                        }
                    }
                    quake_contracts::session::Q2RereleaseEvent::Story { .. }
                    | quake_contracts::session::Q2RereleaseEvent::LocalizedPrint { .. }
                    | quake_contracts::session::Q2RereleaseEvent::Sky { .. } => {
                        self.pending.admit(source.clone());
                    }
                    _ => {}
                }
            }
        }
    }

    /// `selectedLanguage` in TS.
    pub fn selected_language(&self, id: &SeatId) -> String {
        match &self.language_settings {
            None => self
                .seats
                .iter()
                .find(|seat| seat.binding.seat.equals(id))
                .map(|seat| seat.language.clone())
                .unwrap_or_else(|| crate::seat_language::DEFAULT_LANGUAGE.to_string()),
            Some(settings) => settings.read_seat_language(id.index() as usize),
        }
    }

    /// `syncLanguage` in TS: a language change clears the seat
    /// catalog cache.
    fn sync_language(&mut self, index: usize) {
        let seat_id = self.seats[index].binding.seat.clone();
        let language = self.selected_language(&seat_id);
        if language != self.seats[index].language {
            self.seats[index].language = language;
            self.seats[index].catalogs.clear();
        }
    }

    /// `itemVisible` in TS.
    pub fn item_visible(&self, actor: &ActorId, item: &ActorId) -> bool {
        match self
            .seats
            .iter()
            .find(|seat| seat.binding.actor.equals(actor))
        {
            None => true,
            Some(seat) => !seat.hidden_items.contains(item),
        }
    }

    /// Index of the seat with `SeatId`, if any.
    fn seat_index_by_seat(&self, id: &SeatId) -> Option<usize> {
        self.seats
            .iter()
            .position(|seat| seat.binding.seat.equals(id))
    }

    /// Index of the seat with `ActorId`, if any.
    fn seat_index_by_actor(&self, actor: &ActorId) -> Option<usize> {
        self.seats
            .iter()
            .position(|seat| seat.binding.actor.equals(actor))
    }

    /// Merged global + per-seat player names
    /// (`new Map([...names, ...seat.names])` in TS: the seat wins).
    fn merged_names(&self, index: usize) -> HashMap<i64, String> {
        let mut merged = self.names.clone();
        merged.extend(
            self.seats[index]
                .names
                .iter()
                .map(|(slot, name)| (*slot, name.clone())),
        );
        merged
    }

    /// Ensure the `(seat, content)` catalog is loaded for the current
    /// language (`catalog` in TS: sync the language, load once per
    /// language, re-verify the language after the load). Returns the
    /// loaded language; the bytes stay with the host.
    fn ensure_catalog(&mut self, index: usize, content: &ContentId) -> String {
        self.sync_language(index);
        let language = self.seats[index].language.clone();
        self.seats[index]
            .catalogs
            .insert(content.clone(), language.clone());
        language
    }

    /// `sourceLocalizer` in TS: catalog text without player-name
    /// expansion (`q2LocalizedText`).
    pub fn localize_catalog(
        &mut self,
        seat: &SeatId,
        content: &ContentId,
        text: &str,
        args: &[String],
        localizer: &dyn RereleaseLocalizer,
    ) -> Result<String, String> {
        let index = self
            .seat_index_by_seat(seat)
            .ok_or_else(|| "Unknown localization seat".to_string())?;
        let _ = self.ensure_catalog(index, content);
        let seat_id = self.seats[index].binding.seat.clone();
        Ok(localizer.localize(&seat_id, content, text, args))
    }

    /// `localizeMessage` in TS: catalog text plus player-name
    /// expansion over the merged name tables.
    pub fn localize_message(
        &mut self,
        seat: &SeatId,
        content: &ContentId,
        text: &str,
        args: &[String],
        localizer: &dyn RereleaseLocalizer,
    ) -> Result<String, String> {
        let index = self
            .seat_index_by_seat(seat)
            .ok_or_else(|| "Unknown localization seat".to_string())?;
        let _ = self.ensure_catalog(index, content);
        let seat_id = self.seats[index].binding.seat.clone();
        let localized = localizer.localize(&seat_id, content, text, args);
        let names = self.merged_names(index);
        Ok(q2_player_name_tokens(&localized, &names))
    }

    /// Localize for an already-located seat (`prepare` in TS).
    fn localize_at(
        &mut self,
        index: usize,
        content: &ContentId,
        text: &str,
        args: &[String],
        localizer: &dyn RereleaseLocalizer,
    ) -> String {
        let _ = self.ensure_catalog(index, content);
        let seat_id = self.seats[index].binding.seat.clone();
        let localized = localizer.localize(&seat_id, content, text, args);
        let names = self.merged_names(index);
        q2_player_name_tokens(&localized, &names)
    }

    /// Installed languages with labels (`catalog` choice list in TS:
    /// sorted, with `"english"` and the current selection ensured).
    fn available_languages(
        &self,
        index: usize,
        content: &ContentId,
        assets: &dyn RereleaseAssets,
    ) -> Result<Vec<RereleaseLanguageChoice>, String> {
        let mut languages = assets.available_localization_languages(content)?;
        if !languages
            .iter()
            .any(|language| language == crate::seat_language::DEFAULT_LANGUAGE)
        {
            languages.push(crate::seat_language::DEFAULT_LANGUAGE.to_string());
        }
        let current = self.selected_language(&self.seats[index].binding.seat);
        if !languages.contains(&current) {
            languages.push(current);
        }
        languages.sort();
        languages.dedup();
        Ok(languages
            .into_iter()
            .map(|id| RereleaseLanguageChoice {
                label: capitalize(&id),
                id,
            })
            .collect())
    }

    /// `languageBinding` in TS: the choice binding for the seat
    /// language, or `None` for contents outside the q1/q2 families.
    /// The `NativeLanguageSettings` binding is always a choice, so
    /// the TS "Language setting must be a choice" guard cannot
    /// trigger here; the host reloads the catalog after
    /// [`ApplicationRereleasePresentation::write_language`] succeeds
    /// (the TS `catalog(...).catch(failed)` reload).
    pub fn language_binding(
        &mut self,
        seat: &SeatId,
        content: &ContentId,
        assets: &dyn RereleaseAssets,
    ) -> Result<Option<RereleaseLanguageBinding>, String> {
        let family = assets.family(content)?;
        if family != GameFamily::Q1 && family != GameFamily::Q2 {
            return Ok(None);
        }
        let index = self
            .seat_index_by_seat(seat)
            .ok_or_else(|| "Unknown localization seat".to_string())?;
        self.sync_language(index);
        let choices = self.available_languages(index, content, assets)?;
        let _ = self.ensure_catalog(index, content);
        Ok(Some(RereleaseLanguageBinding {
            id: LANGUAGE_BINDING_ID.to_string(),
            label: LANGUAGE_BINDING_LABEL.to_string(),
            category: LANGUAGE_BINDING_CATEGORY.to_string(),
            choices,
            current: self.selected_language(seat),
        }))
    }

    /// Language write (`write` in TS `languageBinding`): validates the
    /// choice, stores it in the cvars or the seat, and clears the
    /// catalog cache. The caller reloads the catalog (`failed` in TS)
    /// after `Ok`.
    pub fn write_language(
        &mut self,
        seat: &SeatId,
        content: &ContentId,
        value: &str,
        assets: &dyn RereleaseAssets,
    ) -> Result<(), String> {
        let index = self
            .seat_index_by_seat(seat)
            .ok_or_else(|| "Unknown localization seat".to_string())?;
        let choices = self.available_languages(index, content, assets)?;
        if !choices.iter().any(|choice| choice.id == value) {
            return Err(format!("Language is not installed: {value}"));
        }
        let seat_index = self.seats[index].binding.seat.index() as usize;
        if let Some(settings) = self.language_settings.as_mut() {
            settings.write_seat_language(seat_index, value)?;
        } else {
            self.seats[index].language = value.to_string();
        }
        self.seats[index].catalogs.clear();
        Ok(())
    }

    /// `loadSkyImages` in TS: the six `env/<name><suffix>` faces with
    /// the missing-image fallback.
    fn load_sky_images(
        assets: &dyn RereleaseAssets,
        content: &ContentId,
        name: &str,
    ) -> Vec<RendererImage> {
        SKY_FACE_SUFFIXES
            .iter()
            .map(|suffix| {
                let path = sky_path(name, suffix);
                assets
                    .load_sky_image(content, &path)
                    .unwrap_or_else(|| assets.missing_sky_image())
            })
            .collect()
    }

    /// `skyImages` in TS: cached sky faces.
    fn sky_images(
        &mut self,
        assets: &dyn RereleaseAssets,
        content: &ContentId,
        name: &str,
    ) -> Vec<RendererImage> {
        let key = (content.clone(), name.to_string());
        if let Some(images) = self.sky_cache.get(&key) {
            return images.clone();
        }
        let images = Self::load_sky_images(assets, content, name);
        self.sky_cache.insert(key, images.clone());
        images
    }

    /// `prepareImageRefresh` in TS (synchronous port returning the
    /// commit value): reloads every current sky through `assets`,
    /// bypassing and (on commit) clearing the cache.
    pub fn prepare_image_refresh(&self, assets: &dyn RereleaseAssets) -> RereleaseImageRefresh {
        let global = match (&self.sky, &self.sky_source) {
            (Some(sky), Some((content, name))) => Some(RereleaseSkyView {
                images: Self::load_sky_images(assets, content, name),
                rotation: sky.rotation,
                auto_rotate: sky.auto_rotate,
                axis: sky.axis,
            }),
            _ => None,
        };
        let seats = self
            .seats
            .iter()
            .map(|seat| match &seat.sky {
                Some(sky) => RereleaseSeatSkyRefresh {
                    seat: seat.binding.seat.clone(),
                    actor: seat.binding.actor.clone(),
                    source: Some(sky.source.clone()),
                    view: Some(RereleaseSkyView {
                        images: Self::load_sky_images(assets, &sky.source.0, &sky.source.1),
                        rotation: sky.view.rotation,
                        auto_rotate: sky.view.auto_rotate,
                        axis: sky.view.axis,
                    }),
                },
                None => RereleaseSeatSkyRefresh {
                    seat: seat.binding.seat.clone(),
                    actor: seat.binding.actor.clone(),
                    source: None,
                    view: None,
                },
            })
            .collect();
        RereleaseImageRefresh { global, seats }
    }

    /// `prepare` in TS (synchronous port): drains the pending ring,
    /// folds userinfo names and skies, localizes stories and
    /// localized prints per seat, and re-localizes retained story
    /// sources.
    pub fn prepare(&mut self, assets: &dyn RereleaseAssets, localizer: &dyn RereleaseLocalizer) {
        let pending = self.pending.take(&mut self.pending_cursor);
        self.pending.retire();
        for source in pending {
            if is_q2_player_userinfo(&source) {
                if let SimulationPresentationEvent::Q2Player {
                    event: quake_contracts::session::Q2PlayerEvent::Userinfo { slot, name, .. },
                } = &source.event
                {
                    if source.recipient.is_none() {
                        self.names.insert(*slot, name.clone());
                        for seat in &mut self.seats {
                            seat.names.remove(slot);
                        }
                    } else if let Some(recipient) = &source.recipient {
                        for seat in &mut self.seats {
                            if recipient.equals(&seat.binding.actor) {
                                seat.names.insert(*slot, name.clone());
                            }
                        }
                    }
                }
                continue;
            }
            if !is_q2_rerelease(&source) {
                continue;
            }
            let SimulationPresentationEvent::Q2Rerelease { event } = &source.event else {
                continue;
            };
            match event {
                quake_contracts::session::Q2RereleaseEvent::Sky {
                    name,
                    rotation,
                    auto_rotate,
                    axis,
                } => {
                    let images = self.sky_images(assets, &source.content, name);
                    let view = RereleaseSkyView {
                        images,
                        rotation: *rotation,
                        auto_rotate: *rotation != 0.0 && *auto_rotate,
                        axis: *axis,
                    };
                    if source.recipient.is_none() {
                        self.sky_source = Some((source.content.clone(), name.clone()));
                        self.sky = Some(view);
                        for seat in &mut self.seats {
                            seat.sky = None;
                        }
                    } else if let Some(recipient) = &source.recipient {
                        for seat in &mut self.seats {
                            if recipient.equals(&seat.binding.actor) {
                                seat.sky = Some(SeatSky {
                                    source: (source.content.clone(), name.clone()),
                                    view: view.clone(),
                                });
                            }
                        }
                    }
                }
                quake_contracts::session::Q2RereleaseEvent::Story { text } => {
                    for index in 0..self.seats.len() {
                        if !recipient_matches(&source, &self.seats[index].binding.actor) {
                            continue;
                        }
                        let localized =
                            self.localize_at(index, &source.content, text, &[], localizer);
                        self.seats[index].story = localized;
                        self.seats[index].story_source =
                            Some((source.content.clone(), text.clone()));
                    }
                }
                quake_contracts::session::Q2RereleaseEvent::LocalizedPrint {
                    actor,
                    level,
                    text,
                    args,
                } => {
                    for index in 0..self.seats.len() {
                        if !recipient_matches(&source, &self.seats[index].binding.actor) {
                            continue;
                        }
                        if let Some(print_actor) = actor {
                            if !self.seats[index].binding.actor.equals(print_actor) {
                                continue;
                            }
                        }
                        let localized =
                            self.localize_at(index, &source.content, text, args, localizer);
                        let target = self.seats[index].binding.actor.clone();
                        let printed = SimulationPresentation {
                            sequence: source.sequence,
                            content: source.content.clone(),
                            seconds: source.seconds,
                            owner: None,
                            recipient: source.recipient.clone(),
                            source_entity: source.source_entity,
                            event: SimulationPresentationEvent::Q2Player {
                                event: quake_contracts::session::Q2PlayerEvent::Print {
                                    target: Some(target),
                                    level: level.clone(),
                                    text: localized,
                                },
                            },
                        };
                        self.prints.admit(printed);
                    }
                }
                _ => {}
            }
        }
        for index in 0..self.seats.len() {
            if let Some((content, raw)) = self.seats[index].story_source.clone() {
                let localized = self.localize_at(index, &content, &raw, &[], localizer);
                self.seats[index].story = localized;
            }
        }
    }

    /// `drainPrints` in TS.
    pub fn drain_prints(&mut self) -> Vec<SimulationPresentation> {
        let taken = self.prints.take(&mut self.prints_cursor);
        self.prints.retire();
        taken
    }

    /// `storyActive` in TS.
    pub fn story_active(&self, actor: &ActorId) -> bool {
        self.seats
            .iter()
            .any(|seat| seat.binding.actor.equals(actor) && !seat.story.is_empty())
    }

    /// Current story text for an actor (the `seat.story` in TS).
    pub fn story_text(&self, actor: &ActorId) -> Option<&str> {
        self.seat_index_by_actor(actor)
            .map(|index| self.seats[index].story.as_str())
    }

    /// `view` in TS: per-seat fog plus per-seat-or-global sky.
    pub fn view(&self, actor: &ActorId, seconds: f64) -> RereleaseView {
        let (q2_fog, q2_sky) = match self.seat_index_by_actor(actor) {
            Some(index) => {
                let seat = &self.seats[index];
                let fog = if seat.fog_received {
                    Some(content_fog_to_scene(&seat.fog.current(seconds)))
                } else {
                    None
                };
                let sky = match &seat.sky {
                    Some(seat_sky) => Some(seat_sky.view.clone()),
                    None => self.sky.clone(),
                };
                (fog, sky)
            }
            None => (None, self.sky.clone()),
        };
        RereleaseView { q2_fog, q2_sky }
    }

    /// `drawStory` in TS: centered white story text. `font_seat` is
    /// the `SeatTextPresentation` seat (`text.seat`); a foreign font
    /// fails with the TS error.
    pub fn draw_story(
        &self,
        actor: &ActorId,
        sink: &mut dyn RereleaseStoryDraw,
        scale: f64,
        font_seat: &SeatId,
    ) -> Result<(), String> {
        let Some(index) = self.seat_index_by_actor(actor) else {
            return Ok(());
        };
        let seat = &self.seats[index];
        if seat.story.is_empty() {
            return Ok(());
        }
        if !font_seat.equals(&seat.binding.seat) {
            return Err("Story font belongs to another seat".to_string());
        }
        let (layout_width, layout_height) = sink.layout_size(&seat.story, scale);
        let max_width = layout_width.max(1.0);
        let (width, height) = sink.draw_size();
        let origin = ((width - layout_width) / 2.0, (height - layout_height) / 2.0);
        sink.draw_story_text(&seat.story, scale, origin, max_width);
        Ok(())
    }
}

/// Whether the envelope is a `q2-player` userinfo event
/// (`source.kind === "q2-player" && source.event.kind === "userinfo"`).
fn is_q2_player_userinfo(source: &SimulationPresentation) -> bool {
    matches!(
        &source.event,
        SimulationPresentationEvent::Q2Player {
            event: quake_contracts::session::Q2PlayerEvent::Userinfo { .. }
        }
    )
}

/// Whether the envelope is a `q2-rerelease` event.
fn is_q2_rerelease(source: &SimulationPresentation) -> bool {
    matches!(
        &source.event,
        SimulationPresentationEvent::Q2Rerelease { .. }
    )
}

/// Broadcast or actor-addressed recipient match
/// (`source.recipient === undefined || source.recipient.equals(actor)`).
fn recipient_matches(source: &SimulationPresentation, actor: &ActorId) -> bool {
    match &source.recipient {
        None => true,
        Some(recipient) => recipient.equals(actor),
    }
}
