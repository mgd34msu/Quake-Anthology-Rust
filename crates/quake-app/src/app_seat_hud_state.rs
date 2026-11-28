// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat HUD state live layer.
//! Port of `src/app/bootstrap/seat-hud-state.ts` (`SeatSourceHud`).
//!
//! The host supplies presentation events and HUD icon assets. This
//! module owns pending/localize admission, POI/damage/inventory/help
//! state, CTF runes/flags, report building and the `presentation()`
//! projection over `quake_foundation` rings/queues.

use std::collections::{HashMap, HashSet};

use quake_contracts::math::{Vec3, Vec4};
use quake_foundation::{BoundedQueue, EventRing};

/// Pending-ring capacity (`new EventRing(8192)`).
pub const PENDING_CAPACITY: usize = 8192;
/// Objective-print ring capacity (`new EventRing(1024)`).
pub const OBJECTIVE_CAPACITY: usize = 1024;
/// Damage queue capacity (`new BoundedQueue(32)`).
pub const DAMAGE_CAPACITY: usize = 32;
/// POI slot limit (`pois.length < 32`).
pub const MAX_POIS: usize = 32;
/// POI default size (`width: 32, height: 32`).
pub const POI_DEFAULT_SIZE: i64 = 32;

/// One loaded HUD picture (`icons.picture` + `icons.load` facts).
#[derive(Clone, Debug, PartialEq)]
pub struct HudImage {
    pub id: String,
    pub width: usize,
    pub height: usize,
    pub is_image: bool,
}

/// HUD icon host (`HudAssets` in TS: load/picture/palette).
pub trait HudIconHost {
    fn load_image(&mut self, content: &str, path: &str) -> Option<HudImage>;
    fn palette_colors(&self, content: &str) -> Option<Vec<u8>>;
}

/// Icon load path (`path.startsWith("/") ? path.slice(1) : pics/{path}.pcx`).
pub fn hud_icon_path(path: &str) -> String {
    match path.strip_prefix('/') {
        Some(rest) => rest.to_string(),
        None => format!("pics/{path}.pcx"),
    }
}

/// Damage picture path (`pics/damage_indicator.pcx`).
pub const DAMAGE_PICTURE_PATH: &str = "pics/damage_indicator.pcx";

/// One HUD prompt (`HudPrompt`: `{ action, binding: "", icon: null }` here).
#[derive(Clone, Debug, PartialEq)]
pub struct HudPrompt {
    pub action: String,
    pub binding: String,
    pub icon: Option<String>,
}

impl HudPrompt {
    /// Prompt as built by `presentation()` (`binding: ""`, `icon: null`).
    pub fn new(action: String) -> Self {
        Self {
            action,
            binding: String::new(),
            icon: None,
        }
    }
}

/// One inventory item (`HudInventoryItem`: `binding`/`icon` are `null` here).
#[derive(Clone, Debug, PartialEq)]
pub struct HudInventoryItem {
    pub id: String,
    pub label: String,
    pub count: i64,
    pub selected: bool,
    pub binding: Option<String>,
    pub icon: Option<String>,
}

/// Boss-bar tint (`color: { x: 0.8, y: 0.12, z: 0.08, w: 1 }`).
pub const HEALTH_BAR_COLOR: Vec4 = Vec4 {
    x: 0.8,
    y: 0.12,
    z: 0.08,
    w: 1.0,
};

/// One health bar (`HudHealthBar`: `id: boss:{slot}`, `maximum: 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudHealthBar {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub maximum: f64,
    pub color: Vec4,
}

/// One help block (`Help` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HudHelp {
    pub title: String,
    pub lines: Vec<String>,
    pub objectives: Vec<HudObjective>,
}

/// One objective row (`{ text, complete }`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudObjective {
    pub text: String,
    pub complete: bool,
}

/// One damage probe (`HudDamageIndicator` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum HudDamageProbe {
    Plain {
        origin: Vec3,
        amount: i64,
        expires_ms: f64,
    },
    Directional {
        direction: Vec3,
        amount: i64,
        color: Vec3,
        health: bool,
        armor: bool,
        shield: bool,
        expires_ms: f64,
    },
}

impl HudDamageProbe {
    pub fn expires_ms(&self) -> f64 {
        match self {
            HudDamageProbe::Plain { expires_ms, .. } => *expires_ms,
            HudDamageProbe::Directional { expires_ms, .. } => *expires_ms,
        }
    }

    pub fn direction(&self) -> Option<Vec3> {
        match self {
            HudDamageProbe::Directional { direction, .. } => Some(*direction),
            HudDamageProbe::Plain { .. } => None,
        }
    }

    pub fn amount(&self) -> i64 {
        match self {
            HudDamageProbe::Plain { amount, .. } => *amount,
            HudDamageProbe::Directional { amount, .. } => *amount,
        }
    }
}

/// Projected damage indicator (picture attached when ready).
#[derive(Clone, Debug, PartialEq)]
pub struct HudDamageIndicator {
    pub probe: HudDamageProbe,
    pub picture: Option<HudImage>,
}

/// One POI (`points()` row: hidden until its image loads).
#[derive(Clone, Debug, PartialEq)]
pub struct HudPointOfInterest {
    pub id: i64,
    pub origin: Vec3,
    pub image: String,
    pub width: i64,
    pub height: i64,
    pub color: Vec4,
    pub hide_on_aim: bool,
    pub expires_ms: f64,
}

/// Pickup record (`pickup` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HudPickup {
    pub name: String,
    pub icon: Option<String>,
    pub expires_ms: f64,
}

/// Help path (`helpPath` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HudHelpPath {
    pub origin: Vec3,
    pub direction: Vec3,
    pub expires_ms: f64,
}

/// Full HUD projection (`presentation()` return).
#[derive(Clone, Debug, PartialEq)]
pub struct HudPresentation {
    pub health_bars: Vec<HudHealthBar>,
    pub help: Option<HudHelp>,
    pub prompts: Vec<HudPrompt>,
    pub inventory: Option<Vec<HudInventoryItem>>,
    pub pickup: Option<HudPickup>,
    pub damage_indicators: Vec<HudDamageIndicator>,
    pub help_path: Option<HudHelpPath>,
}

/// Localizer (`(content, text, args?) => Promise<string>` in TS).
pub type HudLocalizer = Box<dyn Fn(&str, &str, &[String]) -> String>;

/// Inventory entry (`Q2 inventory.entries` row).
#[derive(Clone, Debug, PartialEq)]
pub struct HudInventoryEntry {
    pub item: String,
    pub count: i64,
}

/// Scoreboard row (`Q2 scoreboard.rows` row).
#[derive(Clone, Debug, PartialEq)]
pub struct HudScoreRow {
    pub score: i64,
    pub name: String,
    pub ping: i64,
    pub minutes: i64,
    pub spectator: bool,
}

/// Composed client (`Q1 client` row).
#[derive(Clone, Debug, PartialEq)]
pub struct HudClient {
    pub name: String,
    pub frags: i64,
    pub team: i64,
    pub observer: bool,
}

/// Unit level (`end-of-unit.levels` row).
#[derive(Clone, Debug, PartialEq)]
pub struct HudUnitLevel {
    pub name: String,
    pub map: String,
    pub killed_monsters: i64,
    pub total_monsters: i64,
    pub found_secrets: i64,
    pub total_secrets: i64,
    pub time: i64,
    pub visit_order: i64,
}

/// Presentation event payload (the `source.event` fields the seat HUD reads).
#[derive(Clone, Debug, PartialEq)]
pub enum HudEvent {
    Q2Pickup {
        actor: String,
        name: String,
        icon: String,
    },
    Q2DamageIndicator {
        actor: String,
        origin: Vec3,
        amount: i64,
    },
    Q2Help {
        slot: i64,
        text: String,
    },
    Q2PlayerInventory {
        actor: String,
        visible: Option<bool>,
        entries: Vec<HudInventoryEntry>,
        labels: Vec<(String, String)>,
        selected: String,
    },
    Q2PlayerHelp {
        actor: String,
        visible: bool,
    },
    Q2PlayerView {
        actor: String,
        layouts: u32,
        selected_item: String,
    },
    Q2PlayerScoreboard {
        actor: String,
        rows: Vec<HudScoreRow>,
    },
    MissionObjective {
        actor: String,
        text: String,
        args: Vec<String>,
    },
    MissionStatus {
        actor: String,
        icon_visible: bool,
    },
    Poi {
        actor: String,
        position: Vec3,
        image: String,
        duration: f64,
        color: i64,
    },
    KeyedPoi {
        actor: String,
        key: i64,
        flags: i64,
        position: Vec3,
        image: String,
        color: i64,
        duration: f64,
    },
    RemovePoi {
        actor: String,
        key: i64,
    },
    DirectionalDamage {
        actor: String,
        direction: Vec3,
        damage: i64,
        health: bool,
        armor: bool,
        shield: bool,
    },
    HelpPath {
        actor: String,
        position: Vec3,
        direction: Vec3,
    },
    EndOfUnit {
        levels: Vec<HudUnitLevel>,
        button_time: f64,
    },
    Healthbar {
        actor: String,
        slot: i64,
        visible: bool,
        name: String,
        fraction: f64,
    },
    HelpComputer {
        actor: String,
        visible: bool,
        primary: String,
        secondary: String,
    },
    Q1Client {
        slot: i64,
        client: HudClient,
    },
    Q1ClientLeft {
        slot: i64,
    },
    Q1CtfStatus {
        actor: String,
        red: i64,
        blue: i64,
        flags: i64,
        rune_items: i64,
    },
    Q1CtfCapture {
        team_red: bool,
        total: i64,
    },
}

/// One source event (`SimulationPresentationEvent` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct HudSourceEvent {
    pub kind: String,
    pub content: String,
    pub seconds: f64,
    pub event: HudEvent,
}

impl HudSourceEvent {
    fn is_localize_pending(&self) -> bool {
        self.kind == "q2-rerelease"
            && matches!(
                self.event,
                HudEvent::Healthbar { .. }
                    | HudEvent::HelpComputer { .. }
                    | HudEvent::MissionObjective { .. }
            )
    }
}

/// Objective print row (`objectivePrints` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectivePrint {
    pub text: String,
    pub seconds: f64,
}

/// Internal POI slot (`pois` entry in TS).
#[derive(Clone, Debug, PartialEq)]
struct PoiSlot {
    key: i64,
    flags: i64,
    width: i64,
    height: i64,
    content: String,
    path: String,
    image: Option<String>,
    origin: Vec3,
    expires_ms: f64,
    color_index: i64,
    color: Vec4,
}

/// Internal pickup slot (`pickup` in TS).
#[derive(Clone, Debug, PartialEq)]
struct PickupSlot {
    name: String,
    content: String,
    path: String,
    icon: Option<String>,
    expires_ms: f64,
}

/// Internal damage-picture slot (`damagePicture` in TS).
#[derive(Clone, Debug, PartialEq)]
struct DamagePictureSlot {
    content: String,
    image: Option<HudImage>,
}

/// Internal report slot (`report` in TS).
#[derive(Clone, Debug, PartialEq)]
struct ReportSlot {
    lines: Vec<String>,
    ready_ms: f64,
}

/// Flag state for one flag (`(bits & 4)/(bits & 2)` ladder).
pub fn ctf_flag_name(bits: i64) -> &'static str {
    if (bits & 4) != 0 {
        "dropped"
    } else if (bits & 2) != 0 {
        "carried"
    } else {
        "home"
    }
}

/// Rune labels (`[32, Resistance]` etc. in `presentation()`).
pub fn rune_labels(rune_items: i64) -> Vec<&'static str> {
    [
        (32, "Resistance"),
        (64, "Strength"),
        (128, "Haste"),
        (256, "Regeneration"),
    ]
    .into_iter()
    .filter(|(bit, _)| (rune_items & bit) != 0)
    .map(|(_, label)| label)
    .collect()
}

fn normalize3(value: Vec3) -> Vec3 {
    let length = (value.x as f64).hypot(value.y as f64).hypot(value.z as f64) as f32;
    let length = if length == 0.0 { 1.0 } else { length };
    Vec3 {
        x: value.x / length,
        y: value.y / length,
        z: value.z / length,
    }
}

fn dot3(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Scoreboard row (`${score}  ${name}  ${ping}ms  ${minutes}m...`).
pub fn scoreboard_line(row: &HudScoreRow) -> String {
    let spectator = if row.spectator { "  Spectator" } else { "" };
    format!(
        "{}  {}  {}ms  {}m{spectator}",
        row.score, row.name, row.ping, row.minutes
    )
}

/// Client score line (`${frags}  ${name}...`).
pub fn client_score_line(client: &HudClient) -> String {
    let team = if client.team == 0 {
        String::new()
    } else {
        format!("  Team {}", client.team)
    };
    let spectator = if client.observer { "  Spectator" } else { "" };
    format!("{}  {}{team}{spectator}", client.frags, client.name)
}

/// Unit line (`${name || map}: ${killed}/${total} kills ... m:ss`).
pub fn unit_line(level: &HudUnitLevel) -> String {
    let name = if level.name.is_empty() {
        level.map.as_str()
    } else {
        level.name.as_str()
    };
    // TS: `Math.floor(time / 60)` (floor div) and `Math.floor(time % 60)`
    // (truncated remainder), padded to two columns.
    let minutes = level.time.div_euclid(60);
    let seconds = level.time % 60;
    format!(
        "{name}: {}/{} kills  {}/{} secrets  {minutes}:{seconds:02}",
        level.killed_monsters, level.total_monsters, level.found_secrets, level.total_secrets
    )
}

/// Inventory label (`q2:` strip + `_` → ` ` fallback).
pub fn inventory_label(item: &str, labels: &[(String, String)]) -> String {
    labels
        .iter()
        .find(|(entry, _)| entry == item)
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| item.strip_prefix("q2:").unwrap_or(item).replace('_', " "))
}

/// `SeatSourceHud` in TS.
pub struct SeatHudState {
    actor: String,
    localize: Option<HudLocalizer>,
    pending: EventRing<HudSourceEvent>,
    pending_cursor: quake_foundation::EventCursor,
    objective_prints: EventRing<ObjectivePrint>,
    objective_cursor: quake_foundation::EventCursor,
    objective: String,
    mission_visible: bool,
    bars: HashMap<i64, HudHealthBar>,
    help_text: HashMap<i64, String>,
    help_visible: bool,
    inventory: Option<Vec<HudInventoryItem>>,
    scores_held: bool,
    score_visible: bool,
    score_rows: Vec<String>,
    // TS `Map`: insertion order, `set` on a known slot keeps its place.
    clients: Vec<(i64, HudClient)>,
    report: Option<ReportSlot>,
    pois: Vec<PoiSlot>,
    path: Option<HudHelpPath>,
    flags: i64,
    rune_items: i64,
    help_computer: Option<HudHelp>,
    red: i64,
    blue: i64,
    ctf: bool,
    pickup: Option<PickupSlot>,
    damage: BoundedQueue<HudDamageProbe>,
    damage_picture: Option<DamagePictureSlot>,
    capture: String,
    capture_until: f64,
    missing_pictures: HashSet<String>,
}

impl SeatHudState {
    pub fn new(actor: String, localize: Option<HudLocalizer>) -> Self {
        let mut pending = EventRing::new(PENDING_CAPACITY);
        let pending_cursor = pending.open_cursor(false);
        let mut objective_prints = EventRing::new(OBJECTIVE_CAPACITY);
        let objective_cursor = objective_prints.open_cursor(false);
        Self {
            actor,
            localize,
            pending,
            pending_cursor,
            objective_prints,
            objective_cursor,
            objective: String::new(),
            mission_visible: false,
            bars: HashMap::new(),
            help_text: HashMap::new(),
            help_visible: false,
            inventory: None,
            scores_held: false,
            score_visible: false,
            score_rows: Vec::new(),
            clients: Vec::new(),
            report: None,
            pois: Vec::new(),
            path: None,
            flags: 0,
            rune_items: 0,
            help_computer: None,
            red: 0,
            blue: 0,
            ctf: false,
            pickup: None,
            damage: BoundedQueue::new(DAMAGE_CAPACITY),
            damage_picture: None,
            capture: String::new(),
            capture_until: 0.0,
            missing_pictures: HashSet::new(),
        }
    }

    pub fn actor(&self) -> &str {
        &self.actor
    }

    pub fn drain_objective_prints(&mut self) -> Vec<ObjectivePrint> {
        let taken = self.objective_prints.take(&mut self.objective_cursor);
        self.objective_prints.retire();
        taken
    }

    pub fn inventory_items(&self) -> Option<&Vec<HudInventoryItem>> {
        self.inventory.as_ref()
    }

    pub fn scores(&mut self, down: bool) {
        self.scores_held = down;
    }

    /// `receive` (localize-pending admission in TS).
    pub fn receive(&mut self, source: HudSourceEvent) {
        if self.localize.is_some() && source.is_localize_pending() {
            self.pending.admit(source);
        } else {
            self.apply(source);
        }
    }

    /// `prepare` (pending localize drain + lazy icon/palette loads).
    pub fn prepare<H: HudIconHost>(&mut self, host: &mut H) {
        let pending = self.pending.take(&mut self.pending_cursor);
        self.pending.retire();
        for source in pending {
            let localized = self.localize_source(source);
            self.apply(localized);
        }
        for index in 0..self.pois.len() {
            if self.pois[index].image.is_some() {
                continue;
            }
            let (content, path) = (
                self.pois[index].content.clone(),
                self.pois[index].path.clone(),
            );
            let Some(image) = self.load_optional(host, &content, &hud_icon_path(&path)) else {
                continue;
            };
            if image.is_image {
                self.pois[index].width = image.width as i64;
                self.pois[index].height = image.height as i64;
            }
            self.pois[index].image = Some(image.id);
            if let Some(palette) = host.palette_colors(&content) {
                let byte = (self.pois[index].color_index.max(0) as usize) * 3;
                let component = |offset: usize| {
                    palette.get(byte + offset).copied().unwrap_or(255) as f32 / 255.0
                };
                self.pois[index].color = Vec4 {
                    x: component(0),
                    y: component(1),
                    z: component(2),
                    w: 1.0,
                };
            }
        }
        let needs_damage = self
            .damage_picture
            .as_ref()
            .is_some_and(|slot| slot.image.is_none());
        if needs_damage {
            let content = self
                .damage_picture
                .as_ref()
                .map(|slot| slot.content.clone())
                .unwrap_or_default();
            let image = self.load_optional(host, &content, DAMAGE_PICTURE_PATH);
            if let Some(slot) = self.damage_picture.as_mut() {
                slot.image = image;
            }
        }
        let needs_pickup = self
            .pickup
            .as_ref()
            .is_some_and(|slot| slot.icon.is_none() && !slot.path.is_empty());
        if needs_pickup {
            let (content, path) = self
                .pickup
                .as_ref()
                .map(|slot| (slot.content.clone(), slot.path.clone()))
                .unwrap_or_default();
            let icon = self.load_optional(host, &content, &hud_icon_path(&path));
            if let Some(slot) = self.pickup.as_mut() {
                slot.icon = icon.map(|image| image.id);
            }
        }
    }

    fn localize_source(&self, mut source: HudSourceEvent) -> HudSourceEvent {
        let Some(localize) = &self.localize else {
            return source;
        };
        match &mut source.event {
            HudEvent::Healthbar { name, .. } => {
                let old = name.clone();
                *name = localize(&source.content, &old, &[]);
            }
            HudEvent::HelpComputer {
                primary, secondary, ..
            } => {
                let old_primary = primary.clone();
                let old_secondary = secondary.clone();
                *primary = localize(&source.content, &old_primary, &[]);
                *secondary = localize(&source.content, &old_secondary, &[]);
            }
            HudEvent::MissionObjective { text, args, .. } => {
                let old = text.clone();
                let old_args = args.clone();
                *text = localize(&source.content, &old, &old_args);
                args.clear();
            }
            _ => {}
        }
        source
    }

    fn load_optional(
        &mut self,
        host: &mut impl HudIconHost,
        content: &str,
        path: &str,
    ) -> Option<HudImage> {
        let key = format!("{content}/{path}");
        if self.missing_pictures.contains(&key) {
            return None;
        }
        match host.load_image(content, path) {
            Some(image) => Some(image),
            None => {
                self.missing_pictures.insert(key);
                None
            }
        }
    }

    /// Lazy-loaded POIs (`points()` filters image-less slots).
    pub fn points(&self) -> Vec<HudPointOfInterest> {
        self.pois
            .iter()
            .filter_map(|poi| {
                poi.image.as_ref().map(|image| HudPointOfInterest {
                    id: poi.key,
                    origin: poi.origin,
                    image: image.clone(),
                    width: poi.width,
                    height: poi.height,
                    color: poi.color,
                    hide_on_aim: (poi.flags & 1) != 0,
                    expires_ms: poi.expires_ms,
                })
            })
            .collect()
    }

    fn owns(&self, event: &HudEvent) -> bool {
        match event {
            HudEvent::Q2Pickup { actor, .. }
            | HudEvent::Q2DamageIndicator { actor, .. }
            | HudEvent::Q2PlayerInventory { actor, .. }
            | HudEvent::Q2PlayerHelp { actor, .. }
            | HudEvent::Q2PlayerView { actor, .. }
            | HudEvent::Q2PlayerScoreboard { actor, .. }
            | HudEvent::MissionObjective { actor, .. }
            | HudEvent::MissionStatus { actor, .. }
            | HudEvent::Poi { actor, .. }
            | HudEvent::KeyedPoi { actor, .. }
            | HudEvent::RemovePoi { actor, .. }
            | HudEvent::DirectionalDamage { actor, .. }
            | HudEvent::HelpPath { actor, .. }
            | HudEvent::Healthbar { actor, .. }
            | HudEvent::HelpComputer { actor, .. }
            | HudEvent::Q1CtfStatus { actor, .. } => actor == &self.actor,
            HudEvent::EndOfUnit { .. }
            | HudEvent::Q2Help { .. }
            | HudEvent::Q1Client { .. }
            | HudEvent::Q1ClientLeft { .. }
            | HudEvent::Q1CtfCapture { .. } => true,
        }
    }

    /// `apply` (actor-filtered event application in TS).
    fn apply(&mut self, source: HudSourceEvent) {
        if !self.owns(&source.event) {
            return;
        }
        let content = source.content.clone();
        let seconds = source.seconds;
        match source.event {
            HudEvent::Q2Pickup { name, icon, .. } => {
                self.pickup = Some(PickupSlot {
                    name,
                    content,
                    path: icon,
                    icon: None,
                    expires_ms: seconds * 1000.0 + 3000.0,
                });
            }
            HudEvent::Q2DamageIndicator { origin, amount, .. } => {
                let was_full = self.damage.len() >= DAMAGE_CAPACITY;
                self.damage.push(HudDamageProbe::Plain {
                    origin,
                    amount,
                    expires_ms: seconds * 1000.0 + 800.0,
                });
                if !was_full && self.damage.len() > 8 {
                    self.damage.shift();
                }
            }
            HudEvent::Q2Help { slot, text } => {
                self.help_text.insert(slot, text);
            }
            HudEvent::Q2PlayerInventory {
                visible,
                entries,
                labels,
                selected,
                ..
            } => {
                self.inventory = if visible == Some(false) {
                    None
                } else {
                    Some(
                        entries
                            .into_iter()
                            .filter(|entry| entry.count > 0)
                            .map(|entry| HudInventoryItem {
                                selected: entry.item == selected,
                                label: inventory_label(&entry.item, &labels),
                                id: entry.item,
                                count: entry.count,
                                binding: None,
                                icon: None,
                            })
                            .collect(),
                    )
                };
                if self.inventory.is_some() {
                    self.help_visible = false;
                }
            }
            HudEvent::Q2PlayerHelp { visible, .. } => {
                self.help_visible = visible;
                if visible {
                    self.inventory = None;
                    self.score_visible = false;
                }
            }
            HudEvent::Q2PlayerView {
                layouts,
                selected_item,
                ..
            } => {
                if (layouts & 2) == 0 {
                    self.inventory = None;
                } else if let Some(inventory) = &mut self.inventory {
                    for item in inventory.iter_mut() {
                        item.selected = item.id == selected_item;
                    }
                }
                if (layouts & 1) == 0 {
                    self.help_visible = false;
                    self.score_visible = false;
                }
            }
            HudEvent::Q2PlayerScoreboard { rows, .. } => {
                self.score_rows = rows.iter().map(scoreboard_line).collect();
                self.score_visible = true;
                self.help_visible = false;
                self.inventory = None;
            }
            HudEvent::MissionObjective { text, .. } => {
                self.objective_prints.admit(ObjectivePrint {
                    text: text.clone(),
                    seconds,
                });
                self.objective = text;
            }
            HudEvent::MissionStatus { icon_visible, .. } => {
                self.mission_visible = icon_visible;
            }
            HudEvent::Poi {
                position,
                image,
                duration,
                color,
                ..
            } => {
                self.apply_poi(1, 1, position, image, color, seconds, duration, &content);
            }
            HudEvent::KeyedPoi {
                key,
                flags,
                position,
                image,
                color,
                duration,
                ..
            } => {
                self.apply_poi(
                    key, flags, position, image, color, seconds, duration, &content,
                );
            }
            HudEvent::RemovePoi { key, .. } => {
                if key != 0 {
                    self.pois.retain(|poi| poi.key != key);
                }
            }
            HudEvent::DirectionalDamage {
                direction,
                damage,
                health,
                armor,
                shield,
                ..
            } => {
                self.apply_directional_damage(
                    direction, damage, health, armor, shield, seconds, &content,
                );
            }
            HudEvent::HelpPath {
                position,
                direction,
                ..
            } => {
                self.path = Some(HudHelpPath {
                    origin: position,
                    direction,
                    expires_ms: seconds * 1000.0 + 10000.0,
                });
            }
            HudEvent::EndOfUnit {
                levels,
                button_time,
            } => {
                let mut levels = levels;
                levels.sort_by_key(|level| level.visit_order);
                let lines = levels.iter().map(unit_line).collect();
                self.report = Some(ReportSlot {
                    lines,
                    ready_ms: button_time * 1000.0,
                });
            }
            HudEvent::Healthbar {
                slot,
                visible,
                name,
                fraction,
                ..
            } => {
                if !visible {
                    self.bars.remove(&slot);
                } else {
                    self.bars.insert(
                        slot,
                        HudHealthBar {
                            id: format!("boss:{slot}"),
                            label: name,
                            value: fraction,
                            maximum: 1.0,
                            color: HEALTH_BAR_COLOR,
                        },
                    );
                }
            }
            HudEvent::HelpComputer {
                visible,
                primary,
                secondary,
                ..
            } => {
                self.help_visible = visible;
                if visible {
                    self.inventory = None;
                    self.score_visible = false;
                }
                self.help_computer = Some(HudHelp {
                    title: "Help computer".to_string(),
                    lines: [primary, secondary]
                        .into_iter()
                        .filter(|line| !line.is_empty())
                        .collect(),
                    objectives: Vec::new(),
                });
            }
            HudEvent::Q1Client { slot, client } => {
                match self.clients.iter_mut().find(|(known, _)| *known == slot) {
                    Some((_, known)) => *known = client,
                    None => self.clients.push((slot, client)),
                }
            }
            HudEvent::Q1ClientLeft { slot } => {
                self.clients.retain(|(known, _)| *known != slot);
            }
            HudEvent::Q1CtfStatus {
                red,
                blue,
                flags,
                rune_items,
                ..
            } => {
                self.ctf = true;
                self.red = red;
                self.blue = blue;
                self.flags = flags;
                self.rune_items = rune_items;
            }
            HudEvent::Q1CtfCapture { team_red, total } => {
                self.ctf = true;
                if team_red {
                    self.red = total;
                } else {
                    self.blue = total;
                }
                self.capture = if team_red {
                    "Red captured the flag".to_string()
                } else {
                    "Blue captured the flag".to_string()
                };
                self.capture_until = seconds * 1000.0 + 3000.0;
            }
        }
    }

    fn apply_poi(
        &mut self,
        key: i64,
        flags: i64,
        position: Vec3,
        image: String,
        color: i64,
        seconds: f64,
        duration: f64,
        content: &str,
    ) {
        // `poi` uses key 1; `keyed-poi` uses its key (0 = anonymous).
        let now = seconds * 1000.0;
        let mut index = if key == 0 {
            None
        } else {
            self.pois.iter().position(|poi| poi.key == key)
        };
        if index.is_none() {
            index = self.pois.iter().position(|poi| poi.expires_ms <= now);
        }
        if index.is_none() && self.pois.len() < MAX_POIS {
            index = Some(self.pois.len());
        }
        if index.is_none() {
            // Oldest key-0 slot by expiry (TS linear scan with Infinity).
            let mut oldest = f64::INFINITY;
            let mut found = None;
            for (candidate, poi) in self.pois.iter().enumerate() {
                if poi.key == 0 && poi.expires_ms < oldest {
                    oldest = poi.expires_ms;
                    found = Some(candidate);
                }
            }
            index = found;
        }
        if let Some(index) = index {
            let slot = PoiSlot {
                key,
                flags,
                width: POI_DEFAULT_SIZE,
                height: POI_DEFAULT_SIZE,
                content: content.to_string(),
                path: image,
                image: None,
                origin: position,
                expires_ms: now + duration,
                color_index: color & 255,
                color: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
            };
            if index < self.pois.len() {
                self.pois[index] = slot;
            } else {
                self.pois.push(slot);
            }
        }
    }

    fn apply_directional_damage(
        &mut self,
        direction: Vec3,
        damage: i64,
        health: bool,
        armor: bool,
        shield: bool,
        seconds: f64,
        content: &str,
    ) {
        if self
            .damage_picture
            .as_ref()
            .is_none_or(|slot| slot.content != content)
        {
            self.damage_picture = Some(DamagePictureSlot {
                content: content.to_string(),
                image: None,
            });
        }
        let now = seconds * 1000.0;
        let mut found = None;
        for index in 0..self.damage.len() {
            let Some(probe) = self.damage.at(index) else {
                continue;
            };
            if probe.expires_ms() <= now {
                found = Some(index);
                break;
            }
            if let Some(previous_direction) = probe.direction() {
                if dot3(previous_direction, direction) >= 0.95 {
                    found = Some(index);
                    break;
                }
            }
        }
        let index = match found {
            Some(index) => index,
            None => {
                if self.damage.len() < DAMAGE_CAPACITY {
                    self.damage.len()
                } else {
                    0
                }
            }
        };
        let previous = self.damage.at(index).cloned();
        let retain = previous.filter(|probe| {
            probe.expires_ms() > now
                && probe
                    .direction()
                    .is_some_and(|dir| dot3(dir, direction) >= 0.95)
        });
        let flag = |value: bool| if value { 1.0 } else { 0.0 };
        let color_raw = normalize3(Vec3 {
            x: flag(health) + flag(armor),
            y: flag(shield) + flag(armor),
            z: flag(armor),
        });
        let (retain_amount, retain_color, retain_health, retain_armor, retain_shield) =
            match &retain {
                Some(HudDamageProbe::Directional {
                    amount,
                    color,
                    health,
                    armor,
                    shield,
                    ..
                }) => (*amount, *color, *health, *armor, *shield),
                _ => (
                    0,
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    false,
                    false,
                    false,
                ),
            };
        let color = normalize3(Vec3 {
            x: color_raw.x + retain_color.x,
            y: color_raw.y + retain_color.y,
            z: color_raw.z + retain_color.z,
        });
        self.damage.set_at(
            index,
            HudDamageProbe::Directional {
                direction,
                amount: damage + retain_amount,
                color,
                health: health || retain_health,
                armor: armor || retain_armor,
                shield: shield || retain_shield,
                expires_ms: now + 1000.0,
            },
        );
    }

    /// `presentation` projection (prompts/scores/help/damage at `now`).
    pub fn presentation(&self, now_ms: f64) -> HudPresentation {
        let mut prompts: Vec<HudPrompt> = if self.ctf {
            vec![HudPrompt::new(format!(
                "Red {} - Blue {}",
                self.red, self.blue
            ))]
        } else {
            Vec::new()
        };
        if self.mission_visible && !self.objective.is_empty() {
            prompts.push(HudPrompt::new("New objective".to_string()));
        }
        if self.ctf {
            prompts.push(HudPrompt::new(format!(
                "Red flag {} - Blue flag {}",
                ctf_flag_name(self.flags & 7),
                ctf_flag_name((self.flags >> 3) & 7)
            )));
            for label in rune_labels(self.rune_items) {
                prompts.push(HudPrompt::new(label.to_string()));
            }
        }
        if self.capture_until > now_ms {
            prompts.push(HudPrompt::new(self.capture.clone()));
        }
        let scores: Option<Vec<String>> = if self.score_visible {
            Some(self.score_rows.clone())
        } else if self.scores_held && !self.clients.is_empty() {
            // Stable sort: frags descending, ties keep client insertion order.
            let mut clients: Vec<&HudClient> =
                self.clients.iter().map(|(_, client)| client).collect();
            clients.sort_by_key(|left| std::cmp::Reverse(left.frags));
            Some(clients.into_iter().map(client_score_line).collect())
        } else {
            None
        };
        let damage_picture = self
            .damage_picture
            .as_ref()
            .and_then(|slot| slot.image.clone());
        let mut damage_indicators = Vec::new();
        for probe in self.damage.to_vec() {
            if probe.expires_ms() <= now_ms {
                continue;
            }
            let picture = match (&probe, &damage_picture) {
                (HudDamageProbe::Directional { .. }, Some(image))
                    if image.is_image && image.width > 0 =>
                {
                    Some(image.clone())
                }
                _ => None,
            };
            damage_indicators.push(HudDamageIndicator { probe, picture });
        }
        let mut bar_entries: Vec<_> = self.bars.iter().collect();
        bar_entries.sort_by_key(|(slot, _)| *slot);
        let health_bars: Vec<_> = bar_entries
            .into_iter()
            .map(|(_, bar)| bar.clone())
            .collect();
        let help: Option<HudHelp> = if let Some(report) = &self.report {
            Some(HudHelp {
                title: "Unit complete".to_string(),
                lines: report.lines.clone(),
                objectives: vec![HudObjective {
                    text: if now_ms >= report.ready_ms {
                        "Press attack to continue".to_string()
                    } else {
                        String::new()
                    },
                    complete: false,
                }],
            })
        } else if let Some(lines) = scores {
            Some(HudHelp {
                title: "Scores".to_string(),
                lines,
                objectives: Vec::new(),
            })
        } else if self.help_visible {
            Some(self.help_computer.clone().unwrap_or_else(|| {
                let mut entries: Vec<_> = self.help_text.iter().collect();
                entries.sort_by_key(|(slot, _)| *slot);
                HudHelp {
                    title: "Help computer".to_string(),
                    lines: entries.into_iter().map(|(_, text)| text.clone()).collect(),
                    objectives: Vec::new(),
                }
            }))
        } else {
            None
        };
        HudPresentation {
            health_bars,
            help,
            prompts,
            inventory: self.inventory.clone(),
            pickup: self.pickup.as_ref().map(|slot| HudPickup {
                name: slot.name.clone(),
                icon: slot.icon.clone(),
                expires_ms: slot.expires_ms,
            }),
            damage_indicators,
            help_path: self.path.clone().filter(|path| path.expires_ms > now_ms),
        }
    }
}
