// NEEDS-LIB-REGISTRATION: pub mod app_q3client_wheel; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon/powerup wheel live layer.
//! Port of `src/ui/hud/wheel.ts` (`SeatWeaponWheel`,
//! `WheelItem`, `WheelOptions`, `WeaponWheelServices`,
//! `WheelPresentation`, `CarouselPresentation`): radius/selection-
//! distance validation, angular selection with the q2repro slot-zero
//! deselection quirk, carousel cycling/consumption, hold/time-scale
//! facts, fade opacity, plus the live seat state machine
//! (open/close/input/cycle/command/update/draw-state). The Q1
//! `wheel_launch` kernel owns base item tables; this module owns
//! seat state. No `q3-client` TS file references the wheel: the Q3
//! client reaches it through the shared HUD wiring
//! (`app/bootstrap/ui.ts`), so the live remainder is `wheel.ts`.

use quake_contracts::identity::SeatId;
use quake_contracts::ui::{ControllerAxis, SeatInputEvent, SeatInputEventKind};

/// Wheel default radius.
pub const DEFAULT_RADIUS: f64 = 180.0;

/// Default selection distance.
pub const DEFAULT_SELECTION_DISTANCE: f64 = 140.0;

/// Default fade per second.
pub const DEFAULT_FADE_PER_SECOND: f64 = 3.0;

/// Default carousel timeout (ms).
pub const DEFAULT_CAROUSEL_TIMEOUT: f64 = 400.0;

/// Default carousel lock (ms).
pub const DEFAULT_CAROUSEL_LOCK: f64 = 300.0;

/// Deselect delay (ms) in `update`.
pub const DESELECT_DELAY_MS: f64 = 200.0;

/// Minimum time scale while the wheel is open.
pub const MIN_TIME_SCALE: f64 = 0.1;

/// Wheel mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    Weapons,
    Powerups,
}

impl WheelMode {
    /// TS string union value (`"weapons"` / `"powerups"`).
    pub fn name(self) -> &'static str {
        match self {
            WheelMode::Weapons => "weapons",
            WheelMode::Powerups => "powerups",
        }
    }
}

/// Wheel item (`WheelItem`). Icon fields hold resource ids
/// (`ResourceId | null` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct WheelItem {
    pub id: String,
    pub source_ordinal: i32,
    pub sort_order: i32,
    pub label: String,
    pub owned: bool,
    pub has_ammo: bool,
    pub count: Option<i32>,
    pub warning_count: i32,
    pub icon: Option<String>,
    pub selected_icon: Option<String>,
}

/// Wheel options with TS defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelOptions {
    pub radius: f64,
    pub selection_distance: f64,
    pub fade_per_second: f64,
    pub carousel_timeout: f64,
    pub carousel_lock: f64,
    pub q2_slot_zero_deselect: bool,
}

impl Default for WheelOptions {
    fn default() -> Self {
        Self {
            radius: DEFAULT_RADIUS,
            selection_distance: DEFAULT_SELECTION_DISTANCE,
            fade_per_second: DEFAULT_FADE_PER_SECOND,
            carousel_timeout: DEFAULT_CAROUSEL_TIMEOUT,
            carousel_lock: DEFAULT_CAROUSEL_LOCK,
            q2_slot_zero_deselect: true,
        }
    }
}

impl WheelOptions {
    /// Validate radius/selection-distance (`RangeError` in TS).
    pub fn validate(&self) -> Result<(), String> {
        if self.radius <= 0.0
            || self.selection_distance < 0.0
            || self.selection_distance >= self.radius
        {
            return Err("Wheel radius must exceed selection distance".to_string());
        }
        Ok(())
    }
}

/// Sort items by `(sortOrder, sourceOrdinal)`.
pub fn sort_wheel_items(items: &[WheelItem]) -> Vec<WheelItem> {
    let mut out = items.to_vec();
    out.sort_by(|a, b| {
        a.sort_order
            .cmp(&b.sort_order)
            .then_with(|| a.source_ordinal.cmp(&b.source_ordinal))
    });
    out
}

/// Clamp a cursor position to the wheel radius.
pub fn clamp_cursor(position: (f64, f64), radius: f64) -> (f64, f64) {
    let distance = (position.0 * position.0 + position.1 * position.1).sqrt();
    if distance > radius && distance > 0.0 {
        let factor = radius / distance;
        (position.0 * factor, position.1 * factor)
    } else {
        position
    }
}

/// Angular selection: dot product against the slice direction.
pub fn angle_dot(position: (f64, f64), distance: f64, index: usize, item_count: usize) -> f64 {
    let slice = 2.0 * std::f64::consts::PI / item_count as f64;
    let angle = slice * index as f64;
    (position.0 / distance) * angle.sin() - (position.1 / distance) * angle.cos()
}

/// Is an angle within half a slice of the cursor?
pub fn angle_selected(dot: f64, item_count: usize) -> bool {
    let slice = 2.0 * std::f64::consts::PI / item_count as f64;
    dot > (slice / 2.0).cos()
}

/// Carousel cycle: next owned item with ammo from the current selection.
pub fn carousel_next(
    items: &[WheelItem],
    selected: Option<&str>,
    direction: i32,
) -> Option<String> {
    let owned: Vec<&WheelItem> = items.iter().filter(|item| item.owned).collect();
    if owned.is_empty() {
        return None;
    }
    let start = match selected {
        Some(current) => owned
            .iter()
            .position(|item| item.id == current)
            .map(|pos| pos as i32)
            .unwrap_or(if direction > 0 { -1 } else { 0 }),
        None => {
            if direction > 0 {
                -1
            } else {
                0
            }
        }
    };
    let len = owned.len() as i32;
    for offset in 1..=len {
        let candidate = owned[((start + offset * direction + len) % len) as usize];
        if candidate.has_ammo {
            return Some(candidate.id.clone());
        }
    }
    None
}

/// Carousel command outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarouselCommand {
    Selecting,
    Closing,
    Idle,
}

/// Time scale while open: `max(0.1, 1 - opacity)`.
pub fn time_scale(opacity: f64) -> f64 {
    MIN_TIME_SCALE.max(1.0 - opacity)
}

/// Fade step for one frame: `opacity ± dt * fade`, clamped [0,1].
pub fn fade_step(opacity: f64, elapsed_seconds: f64, fade_per_second: f64, open: bool) -> f64 {
    let direction = if open { 1.0 } else { -1.0 };
    (opacity + elapsed_seconds * fade_per_second * direction).clamp(0.0, 1.0)
}

/// Wheel visibility from opacity/open state.
pub fn wheel_visible(opacity: f64, open: bool) -> bool {
    opacity > 0.0 || open
}

/// Slot-zero deselect quirk gate.
pub fn slot_zero_deselect(
    selected_index: i32,
    q2_quirk: bool,
    pending: f64,
    now: f64,
) -> (Option<String>, f64) {
    let quirk_active = if q2_quirk {
        selected_index != 0
    } else {
        selected_index >= 0
    };
    if quirk_active && pending == 0.0 {
        (None, now + DESELECT_DELAY_MS)
    } else {
        (None, pending)
    }
}

/// Wheel draw presentation (`WheelPresentation`).
#[derive(Clone, Debug, PartialEq)]
pub struct WheelPresentation {
    pub mode: WheelMode,
    pub items: Vec<WheelItem>,
    pub selected: Option<String>,
    pub opacity: f64,
    /// Cursor normalized by radius (`position / radius`).
    pub cursor: (f64, f64),
}

/// Carousel draw presentation (`CarouselPresentation`).
#[derive(Clone, Debug, PartialEq)]
pub struct CarouselPresentation {
    pub items: Vec<WheelItem>,
    pub selected: Option<String>,
}

/// Combined draw state (`SeatWeaponWheel::drawState` result).
#[derive(Clone, Debug, PartialEq)]
pub struct WheelDrawState {
    pub wheel: Option<WheelPresentation>,
    pub carousel: Option<CarouselPresentation>,
}

/// Per-seat command outcome (`SeatWeaponWheel::command` result).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WheelCommandOutcome {
    pub holster: bool,
    pub consume_attack: bool,
}

/// Host services for one seat's wheel (`WeaponWheelServices`).
pub trait WeaponWheelServices {
    fn seat(&self) -> &SeatId;
    fn items(&self, mode: WheelMode) -> Vec<WheelItem>;
    fn active_item(&self) -> Option<String>;
    fn select(&mut self, id: &str, mode: WheelMode, seat: &SeatId);
    fn now(&self) -> f64;
    fn changed(&mut self, seat: &SeatId);
}

/// Wheel open/closed state (`WheelState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelState {
    Closed,
    Open { mode: WheelMode },
}

/// Carousel state (`CarouselState`); times are milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CarouselState {
    Closed,
    Open { until: f64 },
    Closing { until: f64 },
}

/// Live per-seat weapon/powerup wheel (`SeatWeaponWheel`).
#[derive(Clone, Debug)]
pub struct SeatWeaponWheel<S: WeaponWheelServices> {
    services: S,
    options: WheelOptions,
    state: WheelState,
    carousel: CarouselState,
    mode: WheelMode,
    selected: Option<String>,
    carousel_selected: Option<String>,
    position: (f64, f64),
    analog: (f64, f64),
    deselect_time: f64,
    opacity: f64,
    last_update: f64,
    lock_until: f64,
}

impl<S: WeaponWheelServices> SeatWeaponWheel<S> {
    /// Construct with TS constructor validation (`RangeError` -> `Err`).
    pub fn new(services: S, options: WheelOptions) -> Result<Self, String> {
        options.validate()?;
        let last_update = services.now();
        Ok(Self {
            services,
            options,
            state: WheelState::Closed,
            carousel: CarouselState::Closed,
            mode: WheelMode::Weapons,
            selected: None,
            carousel_selected: None,
            position: (0.0, 0.0),
            analog: (0.0, 0.0),
            deselect_time: 0.0,
            opacity: 0.0,
            last_update,
            lock_until: 0.0,
        })
    }

    pub fn services(&self) -> &S {
        &self.services
    }

    pub fn services_mut(&mut self) -> &mut S {
        &mut self.services
    }

    pub fn options(&self) -> &WheelOptions {
        &self.options
    }

    pub fn seat(&self) -> &SeatId {
        self.services.seat()
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, WheelState::Open { .. })
    }

    /// Time scale while fading/open (`timeScale` getter).
    pub fn time_scale(&self) -> f64 {
        time_scale(self.opacity)
    }

    pub fn weapon_lock_until(&self) -> f64 {
        self.lock_until
    }

    pub fn opacity(&self) -> f64 {
        self.opacity
    }

    /// Holster while the weapons wheel is up or the carousel is open.
    pub fn holster(&self) -> bool {
        (!matches!(self.state, WheelState::Closed) && self.mode == WheelMode::Weapons)
            || matches!(self.carousel, CarouselState::Open { .. })
    }

    fn sorted_items(&self, mode: WheelMode) -> Vec<WheelItem> {
        sort_wheel_items(&self.services.items(mode))
    }

    /// Open the wheel; `false` when the mode has no items.
    pub fn open(&mut self, mode: WheelMode) -> bool {
        if self.sorted_items(mode).is_empty() {
            return false;
        }
        self.mode = mode;
        self.state = WheelState::Open { mode };
        self.selected = None;
        self.deselect_time = 0.0;
        self.position = (0.0, 0.0);
        self.analog = (0.0, 0.0);
        let seat = self.services.seat().clone();
        self.services.changed(&seat);
        true
    }

    /// Close the wheel, optionally selecting the highlighted owned item.
    pub fn close(&mut self, select: bool) {
        if !self.is_open() {
            return;
        }
        self.state = WheelState::Closed;
        let selected = self
            .sorted_items(self.mode)
            .into_iter()
            .find(|item| Some(&item.id) == self.selected.as_ref());
        let seat = self.services.seat().clone();
        if select {
            if let Some(item) = selected.filter(|item| item.owned) {
                self.services.select(&item.id, self.mode, &seat);
            }
        }
        self.services.changed(&seat);
    }

    /// Seat input; `Err` mirrors the TS throw for another seat's event.
    /// Returns whether the wheel consumed the event.
    pub fn input(&mut self, event: &SeatInputEvent) -> Result<bool, String> {
        if event.seat != *self.services.seat() {
            return Err("Weapon wheel input belongs to another seat".to_string());
        }
        if !self.is_open() {
            return Ok(false);
        }
        if let SeatInputEventKind::Focus { focused: false } = event.kind {
            self.close(false);
            return Ok(true);
        }
        match &event.kind {
            SeatInputEventKind::MouseMotion { delta, .. } => {
                let next = (
                    self.position.0 + f64::from(delta.x),
                    self.position.1 + f64::from(delta.y),
                );
                self.move_cursor(next);
            }
            SeatInputEventKind::ControllerAxis { axis, value, .. }
                if matches!(axis, ControllerAxis::RightX | ControllerAxis::RightY) =>
            {
                if *axis == ControllerAxis::RightX {
                    self.analog.0 = *value;
                } else {
                    self.analog.1 = *value;
                }
                let next = (
                    self.analog.0 * self.options.radius,
                    self.analog.1 * self.options.radius,
                );
                self.move_cursor(next);
            }
            _ => {}
        }
        Ok(matches!(
            event.kind,
            SeatInputEventKind::MouseMotion { .. }
                | SeatInputEventKind::ControllerAxis { .. }
        ))
    }

    fn move_cursor(&mut self, position: (f64, f64)) {
        self.position = clamp_cursor(position, self.options.radius);
    }

    /// Cycle the weapons carousel (`direction` is `-1 | 1` in TS).
    pub fn cycle(&mut self, direction: i32) {
        let items: Vec<WheelItem> = self
            .sorted_items(WheelMode::Weapons)
            .into_iter()
            .filter(|item| item.owned)
            .collect();
        if items.is_empty() {
            self.carousel = CarouselState::Closed;
            return;
        }
        if !matches!(self.carousel, CarouselState::Open { .. }) {
            self.carousel_selected = self.services.active_item();
        }
        let start = items
            .iter()
            .position(|item| Some(&item.id) == self.carousel_selected.as_ref())
            .map(|pos| pos as i32)
            .unwrap_or(if direction > 0 { -1 } else { 0 });
        let len = items.len() as i32;
        for offset in 1..=len {
            let candidate = &items[((start + offset * direction + len) % len) as usize];
            if candidate.has_ammo {
                self.carousel_selected = Some(candidate.id.clone());
                break;
            }
        }
        self.carousel = CarouselState::Open {
            until: self.services.now() + self.options.carousel_timeout,
        };
        let seat = self.services.seat().clone();
        self.services.changed(&seat);
    }

    /// Called once for the seat's command, before its provider encodes
    /// source button bits.
    pub fn command(&mut self, attack: bool, now_milliseconds: f64) -> WheelCommandOutcome {
        if let CarouselState::Closing { until } = self.carousel {
            if now_milliseconds >= until {
                self.carousel = CarouselState::Closed;
            }
        }
        let selecting = matches!(self.carousel, CarouselState::Open { .. });
        if let CarouselState::Open { until } = self.carousel {
            if attack || now_milliseconds >= until {
                let selected = self
                    .sorted_items(WheelMode::Weapons)
                    .into_iter()
                    .find(|item| {
                        Some(&item.id) == self.carousel_selected.as_ref()
                            && item.owned
                            && item.has_ammo
                    });
                match selected {
                    Some(item) if Some(&item.id) != self.services.active_item().as_ref() => {
                        let seat = self.services.seat().clone();
                        self.services
                            .select(&item.id, WheelMode::Weapons, &seat);
                        self.lock_until = now_milliseconds + self.options.carousel_lock;
                        self.carousel = CarouselState::Closing {
                            until: self.lock_until,
                        };
                    }
                    _ => self.carousel = CarouselState::Closed,
                }
            }
        }
        WheelCommandOutcome {
            holster: self.holster() || selecting,
            consume_attack: attack && selecting,
        }
    }

    /// Advance fade and angular selection at `now_milliseconds`.
    pub fn update(&mut self, now_milliseconds: f64) {
        let elapsed = (now_milliseconds - self.last_update).max(0.0) / 1000.0;
        self.last_update = now_milliseconds;
        self.opacity = fade_step(
            self.opacity,
            elapsed,
            self.options.fade_per_second,
            self.is_open(),
        );
        if !self.is_open() {
            return;
        }
        let items = self.sorted_items(self.mode);
        if items.is_empty() {
            self.close(false);
            return;
        }
        let distance = (self.position.0 * self.position.0 + self.position.1 * self.position.1).sqrt();
        let prior = self.selected.clone();
        if distance > self.options.selection_distance {
            for (index, item) in items.iter().enumerate() {
                if item.owned {
                    let dot = angle_dot(self.position, distance, index, items.len());
                    if angle_selected(dot, items.len()) {
                        self.selected = Some(item.id.clone());
                        self.deselect_time = 0.0;
                    }
                }
            }
        } else {
            let selected_index = items
                .iter()
                .position(|item| Some(&item.id) == self.selected.as_ref())
                .map(|pos| pos as i32)
                .unwrap_or(-1);
            let quirk_active = if self.options.q2_slot_zero_deselect {
                selected_index != 0
            } else {
                selected_index >= 0
            };
            if quirk_active && self.deselect_time == 0.0 {
                self.deselect_time = now_milliseconds + DESELECT_DELAY_MS;
            }
        }
        if self.deselect_time != 0.0 && self.deselect_time < now_milliseconds {
            self.selected = None;
            self.deselect_time = 0.0;
        }
        if prior != self.selected {
            let seat = self.services.seat().clone();
            self.services.changed(&seat);
        }
    }

    /// Advance at the services clock (`update()` default in TS).
    pub fn update_now(&mut self) {
        let now = self.services.now();
        self.update(now);
    }

    /// Current wheel/carousel presentations for drawing.
    pub fn draw_state(&self) -> WheelDrawState {
        WheelDrawState {
            wheel: if wheel_visible(self.opacity, self.is_open()) {
                Some(WheelPresentation {
                    mode: self.mode,
                    items: self.sorted_items(self.mode),
                    selected: self.selected.clone(),
                    opacity: self.opacity,
                    cursor: (
                        self.position.0 / self.options.radius,
                        self.position.1 / self.options.radius,
                    ),
                })
            } else {
                None
            },
            carousel: if matches!(self.carousel, CarouselState::Open { .. }) {
                Some(CarouselPresentation {
                    items: self
                        .sorted_items(WheelMode::Weapons)
                        .into_iter()
                        .filter(|item| item.owned)
                        .collect(),
                    selected: self.carousel_selected.clone(),
                })
            } else {
                None
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn options_validation() {
        assert!(WheelOptions::default().validate().is_ok());
        let mut bad = WheelOptions::default();
        bad.selection_distance = bad.radius;
        assert_eq!(
            bad.validate().unwrap_err(),
            "Wheel radius must exceed selection distance"
        );
    }

    #[test]
    fn item_sorting() {
        let items = vec![
            WheelItem {
                id: "b".to_string(),
                source_ordinal: 2,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
            WheelItem {
                id: "a".to_string(),
                source_ordinal: 1,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
            WheelItem {
                id: "c".to_string(),
                source_ordinal: 9,
                sort_order: 0,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
        ];
        let sorted = sort_wheel_items(&items);
        assert_eq!(sorted[0].id, "c");
        assert_eq!(sorted[1].id, "a");
    }

    #[test]
    fn cursor_and_angle() {
        let clamped = clamp_cursor((360.0, 0.0), 180.0);
        assert!((clamped.0 - 180.0).abs() < 1e-9);
        let dot = angle_dot((0.0, -170.0), 170.0, 0, 8);
        assert!(angle_selected(dot, 8));
        let dot_far = angle_dot((170.0, 0.0), 170.0, 0, 8);
        assert!(!angle_selected(dot_far, 8));
    }

    #[test]
    fn carousel_cycle() {
        let items = vec![
            WheelItem {
                id: "w1".to_string(),
                source_ordinal: 1,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: false,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
            WheelItem {
                id: "w2".to_string(),
                source_ordinal: 2,
                sort_order: 2,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
            WheelItem {
                id: "w3".to_string(),
                source_ordinal: 3,
                sort_order: 3,
                label: "".to_string(),
                owned: false,
                has_ammo: true,
                count: None,
                warning_count: 0,
                icon: None,
                selected_icon: None,
            },
        ];
        assert_eq!(carousel_next(&items, Some("w1"), 1).as_deref(), Some("w2"));
        assert_eq!(carousel_next(&items, None, -1).as_deref(), Some("w2"));
        let unowned: Vec<WheelItem> = items.into_iter().filter(|i| !i.owned).collect();
        assert_eq!(carousel_next(&unowned, None, 1), None);
        let mut set = HashSet::new();
        set.insert("w2".to_string());
        assert!(set.contains("w2"));
    }

    #[test]
    fn fade_and_scale() {
        assert_eq!(time_scale(0.0), 1.0);
        assert_eq!(time_scale(0.5), 0.5);
        assert_eq!(time_scale(5.0), MIN_TIME_SCALE);
        assert_eq!(fade_step(0.0, 1.0, 3.0, true), 1.0);
        assert_eq!(fade_step(1.0, 1.0, 3.0, false), 0.0);
        assert!(wheel_visible(0.0, true));
        assert!(!wheel_visible(0.0, false));
    }
}
