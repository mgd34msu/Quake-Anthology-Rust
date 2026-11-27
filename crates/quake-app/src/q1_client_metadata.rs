// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client metadata rows.
//! Port of `src/app/bootstrap/q1-service-presentation.ts`
//! (`updateQ1ClientMetadata`).

use std::collections::HashMap;

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::presentation::same_presentation_owner;
use quake_contracts::render::RendererImage;
use quake_contracts::session::{
    ContentId, PresentationOwnerEvent, Q1ClientMetadataEvent as ContractQ1ClientMetadataEvent,
    Q1ClientMetadataEventKind, Q1ClientMetadataValue, SimulationPresentation,
    SimulationPresentationEvent,
};

/// One scoreboard row.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Q1ClientRow {
    pub slot: i64,
    pub name: String,
    pub colors: i64,
    pub frags: i64,
    pub ping: Option<i64>,
    pub social: Option<String>,
    pub player_info: Option<String>,
}

/// A client metadata event.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ClientMetadataEvent {
    Name { slot: i64, value: String },
    Colors { slot: i64, value: i64 },
    Frags { slot: i64, value: i64 },
    Ping { slot: i64, value: i64 },
    Social { slot: i64, value: String },
    PlayerInfo { slot: i64, value: String },
}

impl Q1ClientMetadataEvent {
    fn slot(&self) -> i64 {
        match self {
            Q1ClientMetadataEvent::Name { slot, .. } => *slot,
            Q1ClientMetadataEvent::Colors { slot, .. } => *slot,
            Q1ClientMetadataEvent::Frags { slot, .. } => *slot,
            Q1ClientMetadataEvent::Ping { slot, .. } => *slot,
            Q1ClientMetadataEvent::Social { slot, .. } => *slot,
            Q1ClientMetadataEvent::PlayerInfo { slot, .. } => *slot,
        }
    }
}

/// `updateQ1ClientMetadata`: fold an event into the slot table.
pub fn update_q1_client_metadata(
    table: &mut HashMap<i64, Q1ClientRow>,
    event: &Q1ClientMetadataEvent,
) {
    let slot = event.slot();
    let mut row = table.get(&slot).cloned().unwrap_or_default();
    row.slot = slot;
    match event {
        Q1ClientMetadataEvent::Name { value, .. } => row.name = value.clone(),
        Q1ClientMetadataEvent::Colors { value, .. } => row.colors = *value,
        Q1ClientMetadataEvent::Frags { value, .. } => row.frags = *value,
        Q1ClientMetadataEvent::Ping { value, .. } => row.ping = Some(*value),
        Q1ClientMetadataEvent::Social { value, .. } => row.social = Some(value.clone()),
        Q1ClientMetadataEvent::PlayerInfo { value, .. } => row.player_info = Some(value.clone()),
    }
    table.insert(slot, row);
}

/// Rows sorted by slot for display.
pub fn q1_client_rows(table: &HashMap<i64, Q1ClientRow>) -> Vec<Q1ClientRow> {
    let mut rows: Vec<Q1ClientRow> = table.values().cloned().collect();
    rows.sort_by_key(|row| row.slot);
    rows
}

/// `SKY_FACE_SUFFIXES` in `src/materials/sky.ts`.
pub const SKY_FACE_SUFFIXES: [&str; 6] = ["rt", "lf", "bk", "ft", "up", "dn"];

/// Options passed to `SceneTextureLoader.load` for a sky face
/// (`{ family: "q1", wrap: "clamp", mipmap: false, usage: "sky" }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1TextureLoadOptions {
    pub family: String,
    pub wrap: String,
    pub mipmap: bool,
    pub usage: String,
}

impl Q1TextureLoadOptions {
    pub fn sky() -> Self {
        Self {
            family: "q1".to_string(),
            wrap: "clamp".to_string(),
            mipmap: false,
            usage: "sky".to_string(),
        }
    }
}

/// One loaded sky texture face (`SceneTexture.image` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1LoadedTexture {
    pub image: RendererImage,
}

/// Texture seam behind `ProviderSceneAssets.textures` (`SceneTextureLoader`).
pub trait Q1TextureLoader {
    fn load(&self, path: &str, options: &Q1TextureLoadOptions) -> Option<Q1LoadedTexture>;
    fn missing_image(&self) -> RendererImage;
}

/// `Q1ServiceAssets` in `src/app/bootstrap/q1-service-presentation.ts`.
pub trait Q1ServiceAssets {
    fn provider(&self, content: &ContentId) -> Result<Box<dyn Q1TextureLoader>, String>;
}

/// `Q2SkyView` in `src/render/scene/q2-sky.ts` carried as
/// `WorldViewInput.sourceSky` (`NonNullable<WorldViewInput["sourceSky"]>`
/// in `q1-service-presentation.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceSky {
    pub images: Vec<RendererImage>,
    pub rotation: f64,
    pub auto_rotate: bool,
    pub axis: Vec3,
}

/// `SkySelection` in `q1-service-presentation.ts`.
#[derive(Clone, Debug)]
struct Q1SkySelection {
    /// Object-identity token: TS `publish` checks reference
    /// membership (`selections().includes(selection)`), so every
    /// selection created by `apply` or re-cloned by a `refreshed`
    /// owner event is a new identity and stale publishes must be
    /// rejected.
    id: u64,
    content: ContentId,
    name: String,
    ready: bool,
    value: Option<Q1SourceSky>,
}

/// `ClientTables` in `q1-service-presentation.ts`.
#[derive(Clone, Debug)]
struct Q1ClientTables {
    shared: HashMap<i64, Q1ClientRow>,
    recipients: HashMap<ActorId, HashMap<i64, Q1ClientRow>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SkyKey {
    Shared,
    Actor(ActorId),
}

/// Retained image-refresh replacement (`prepareImageRefresh` return value).
#[derive(Clone, Debug)]
pub struct Q1ImageRefresh {
    replacements: Vec<(SkyKey, Q1SkySelection, Option<Q1SourceSky>)>,
}

impl Q1ImageRefresh {
    pub fn commit(self, presentation: &mut Q1ServicePresentation) {
        if presentation.closed {
            return;
        }
        for (key, selection, sky) in self.replacements {
            presentation.publish_by_key(&key, selection, sky);
        }
    }
}

/// `Q1ServicePresentation` in `src/app/bootstrap/q1-service-presentation.ts`.
/// Source slots are scoreboard indices, not engine actors or platform identities.
#[derive(Clone, Debug)]
pub struct Q1ServicePresentation {
    shared_sky: Option<Q1SkySelection>,
    skies: HashMap<ActorId, Q1SkySelection>,
    tables: HashMap<ContentId, Q1ClientTables>,
    closed: bool,
    retained: HashMap<String, SimulationPresentation>,
    /// Sky-selection identity counter (see [`Q1SkySelection::id`]).
    /// Monotonic; never reset, so pre-reset snapshots cannot collide
    /// with post-reset selections.
    next_sky_id: u64,
}

impl Default for Q1ServicePresentation {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1ServicePresentation {
    pub fn new() -> Self {
        Self {
            shared_sky: None,
            skies: HashMap::new(),
            tables: HashMap::new(),
            closed: false,
            retained: HashMap::new(),
            next_sky_id: 0,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `receive` in `q1-service-presentation.ts`.
    pub fn receive(&mut self, events: &[SimulationPresentation]) {
        assert!(!self.closed, "Q1 service presentation is closed");
        for source in events {
            match &source.event {
                SimulationPresentationEvent::PresentationOwner { event } => match event {
                    PresentationOwnerEvent::Refreshed { .. } => {
                        // TS re-clones each selection (`{ ...sky }`);
                        // the clone is a new object, so in-flight
                        // publishes referencing the old objects are
                        // no-ops. Bumping the identity token
                        // reproduces that here.
                        let mut next = self.next_sky_id;
                        if let Some(shared) = &mut self.shared_sky {
                            next = next.wrapping_add(1);
                            shared.id = next;
                        }
                        for sky in self.skies.values_mut() {
                            next = next.wrapping_add(1);
                            sky.id = next;
                        }
                        self.next_sky_id = next;
                        continue;
                    }
                    PresentationOwnerEvent::Retired { owner } => {
                        self.retained.retain(|_, retained| {
                            !same_presentation_owner(retained.owner.as_ref(), Some(owner))
                        });
                        self.shared_sky = None;
                        self.skies.clear();
                        self.tables.clear();
                        let mut values: Vec<SimulationPresentation> =
                            self.retained.values().cloned().collect();
                        values.sort_by_key(|e| e.sequence);
                        self.apply(&values);
                    }
                },
                SimulationPresentationEvent::Q1Sky { .. }
                | SimulationPresentationEvent::Q1Client { .. } => {
                    let recipient_key = match &source.recipient {
                        None => "world".to_string(),
                        Some(actor) => format!("{}:{}", actor.slot(), actor.generation()),
                    };
                    let key = match &source.event {
                        SimulationPresentationEvent::Q1Sky { .. } => {
                            format!("sky:{}", recipient_key)
                        }
                        SimulationPresentationEvent::Q1Client {
                            event: client_event,
                        } => {
                            let kind_str = match client_event.kind {
                                Q1ClientMetadataEventKind::Name => "name",
                                Q1ClientMetadataEventKind::Social => "social",
                                Q1ClientMetadataEventKind::PlayerInfo => "player-info",
                                Q1ClientMetadataEventKind::Colors => "colors",
                                Q1ClientMetadataEventKind::Frags => "frags",
                                Q1ClientMetadataEventKind::Ping => "ping",
                            };
                            format!(
                                "{}:{}:{}:{}",
                                source.content, client_event.slot, kind_str, recipient_key
                            )
                        }
                        _ => unreachable!(),
                    };
                    self.retained.insert(key, source.clone());
                    self.apply(std::slice::from_ref(source));
                }
                _ => {}
            }
        }
    }

    /// New selection identity, mirroring the fresh object TS `apply`
    /// creates per sky event (`{ content, name, ready: false, value:
    /// null }`).
    fn mint_selection(&mut self, content: ContentId, name: String) -> Q1SkySelection {
        self.next_sky_id = self.next_sky_id.wrapping_add(1);
        Q1SkySelection {
            id: self.next_sky_id,
            content,
            name,
            ready: false,
            value: None,
        }
    }

    fn apply(&mut self, events: &[SimulationPresentation]) {
        for source in events {
            match &source.event {
                SimulationPresentationEvent::Q1Sky { event } => {
                    let selection = self.mint_selection(source.content.clone(), event.name.clone());
                    if let Some(recipient) = &source.recipient {
                        self.skies.insert(recipient.clone(), selection);
                    } else {
                        self.shared_sky = Some(selection);
                        self.skies.clear();
                    }
                }
                SimulationPresentationEvent::Q1Client { event } => {
                    let tables = self
                        .tables
                        .entry(source.content.clone())
                        .or_insert_with(|| Q1ClientTables {
                            shared: HashMap::new(),
                            recipients: HashMap::new(),
                        });
                    if let Some(recipient) = &source.recipient {
                        let shared_clone = tables.shared.clone();
                        let table = tables
                            .recipients
                            .entry(recipient.clone())
                            .or_insert(shared_clone);
                        Self::update_row(table, event);
                    } else {
                        Self::update_row(&mut tables.shared, event);
                        for table in tables.recipients.values_mut() {
                            Self::update_row(table, event);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn update_row(table: &mut HashMap<i64, Q1ClientRow>, event: &ContractQ1ClientMetadataEvent) {
        let local = match (&event.kind, &event.value) {
            (Q1ClientMetadataEventKind::Name, Q1ClientMetadataValue::Text(v)) => {
                Some(Q1ClientMetadataEvent::Name {
                    slot: event.slot,
                    value: v.clone(),
                })
            }
            (Q1ClientMetadataEventKind::Social, Q1ClientMetadataValue::Text(v)) => {
                Some(Q1ClientMetadataEvent::Social {
                    slot: event.slot,
                    value: v.clone(),
                })
            }
            (Q1ClientMetadataEventKind::PlayerInfo, Q1ClientMetadataValue::Text(v)) => {
                Some(Q1ClientMetadataEvent::PlayerInfo {
                    slot: event.slot,
                    value: v.clone(),
                })
            }
            (Q1ClientMetadataEventKind::Colors, Q1ClientMetadataValue::Integer(v)) => {
                Some(Q1ClientMetadataEvent::Colors {
                    slot: event.slot,
                    value: *v,
                })
            }
            (Q1ClientMetadataEventKind::Frags, Q1ClientMetadataValue::Integer(v)) => {
                Some(Q1ClientMetadataEvent::Frags {
                    slot: event.slot,
                    value: *v,
                })
            }
            (Q1ClientMetadataEventKind::Ping, Q1ClientMetadataValue::Integer(v)) => {
                Some(Q1ClientMetadataEvent::Ping {
                    slot: event.slot,
                    value: *v,
                })
            }
            _ => None,
        };
        if let Some(local_event) = local {
            update_q1_client_metadata(table, &local_event);
        }
    }

    fn selections_snapshot(&self) -> Vec<(SkyKey, Q1SkySelection)> {
        let mut out = Vec::new();
        if let Some(shared) = &self.shared_sky {
            out.push((SkyKey::Shared, shared.clone()));
        }
        for (actor, sky) in &self.skies {
            out.push((SkyKey::Actor(actor.clone()), sky.clone()));
        }
        out
    }

    /// `load` in `q1-service-presentation.ts` (synchronous port; the TS
    /// version awaits `provider.textures.load` for each face).
    fn load(
        &self,
        selection: &Q1SkySelection,
        assets: &dyn Q1ServiceAssets,
    ) -> Option<Q1SourceSky> {
        if selection.name.is_empty() {
            return None;
        }
        let provider = assets.provider(&selection.content).ok()?;
        let options = Q1TextureLoadOptions::sky();
        let mut images = Vec::with_capacity(SKY_FACE_SUFFIXES.len());
        let mut found = false;
        for suffix in &SKY_FACE_SUFFIXES {
            let base = format!("gfx/env/{}{}", selection.name, suffix);
            let tga_path = format!("{}.tga", base);
            let png_path = format!("{}.png", base);
            let loaded = provider
                .load(&tga_path, &options)
                .or_else(|| provider.load(&png_path, &options));
            if let Some(texture) = loaded {
                found = true;
                images.push(texture.image);
            } else {
                images.push(provider.missing_image());
            }
        }
        if !found {
            return None;
        }
        Some(Q1SourceSky {
            images,
            rotation: 0.0,
            auto_rotate: false,
            axis: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        })
    }

    /// `publish` in `q1-service-presentation.ts`: publish only if the
    /// selection identity is unchanged (TS
    /// `selections().includes(selection)`), which the identity token
    /// plus the (content, name) pair reproduce.
    fn publish_by_key(&mut self, key: &SkyKey, expected: Q1SkySelection, sky: Option<Q1SourceSky>) {
        if self.closed {
            return;
        }
        match key {
            SkyKey::Shared => {
                let Some(current) = &mut self.shared_sky else {
                    return;
                };
                if current.id != expected.id
                    || current.content != expected.content
                    || current.name != expected.name
                {
                    return;
                }
                current.value = sky;
                current.ready = true;
            }
            SkyKey::Actor(actor) => {
                let Some(current) = self.skies.get_mut(actor) else {
                    return;
                };
                if current.id != expected.id
                    || current.content != expected.content
                    || current.name != expected.name
                {
                    return;
                }
                current.value = sky;
                current.ready = true;
            }
        }
    }

    /// `prepare` in `q1-service-presentation.ts` (synchronous port of the
    /// `Promise.all` version).
    pub fn prepare(&mut self, assets: &dyn Q1ServiceAssets) {
        assert!(!self.closed, "Q1 service presentation is closed");
        let pending: Vec<(SkyKey, Q1SkySelection)> = self
            .selections_snapshot()
            .into_iter()
            .filter(|(_, sel)| !sel.ready)
            .collect();
        for (key, snapshot) in pending {
            let sky = self.load(&snapshot, assets);
            self.publish_by_key(&key, snapshot, sky);
        }
    }

    /// `prepareImageRefresh` in `q1-service-presentation.ts` (synchronous
    /// port returning the commit value).
    pub fn prepare_image_refresh(&mut self, assets: &dyn Q1ServiceAssets) -> Q1ImageRefresh {
        assert!(!self.closed, "Q1 service presentation is closed");
        let all = self.selections_snapshot();
        let mut replacements = Vec::with_capacity(all.len());
        for (key, snapshot) in all {
            let sky = self.load(&snapshot, assets);
            replacements.push((key, snapshot, sky));
        }
        Q1ImageRefresh { replacements }
    }

    /// `view` in `q1-service-presentation.ts`: `Pick<WorldViewInput, "sourceSky">`.
    pub fn view(&self, actor: &ActorId) -> Option<Q1SourceSky> {
        let selection = self.skies.get(actor).or(self.shared_sky.as_ref());
        selection.and_then(|sel| sel.value.clone())
    }

    /// `clients` in `q1-service-presentation.ts`.
    pub fn clients(&self, content: &ContentId, actor: &ActorId) -> Vec<Q1ClientRow> {
        let Some(tables) = self.tables.get(content) else {
            return Vec::new();
        };
        let table = tables.recipients.get(actor).or(Some(&tables.shared));
        match table {
            Some(map) => q1_client_rows(map),
            None => Vec::new(),
        }
    }

    /// `retire` in `q1-service-presentation.ts`.
    pub fn retire(&mut self, actor: &ActorId) {
        self.skies.remove(actor);
        for tables in self.tables.values_mut() {
            tables.recipients.remove(actor);
        }
        self.retained.retain(|_, source| match &source.recipient {
            Some(recipient) => !recipient.equals(actor),
            None => true,
        });
    }

    /// `reset` in `q1-service-presentation.ts`.
    pub fn reset(&mut self) {
        self.retained.clear();
        self.shared_sky = None;
        self.skies.clear();
        self.tables.clear();
    }

    /// `close` in `q1-service-presentation.ts`.
    pub fn close(&mut self) {
        self.reset();
        self.closed = true;
    }
}
