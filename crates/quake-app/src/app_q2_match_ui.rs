// NEEDS-LIB-REGISTRATION: pub mod app_q2_match_ui; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 match UI live layer.
//! Port of `src/app/bootstrap/q2-match-ui.ts` (`Q2MatchUi`).
//!
//! The host supplies `ctf`/`lmctf` composition events, the command/print
//! sinks and the menu controller. This module owns actor filtering,
//! prompt assembly, score-log/match-status printing, scoreboard/menu/
//! admin-settings definitions, the `ctf-menu` action wrapping, the
//! LMCTF command-string split and `ctf-settings` mapping. Controller
//! calls (`closeAll`/`register`/`openMenu` and the register disposer)
//! are recorded as [`MatchUiEffect`]s in TS order for the host to
//! dispatch; [`Q2MatchUi::current_menu`] holds the registered
//! definition and [`Q2MatchUi::menu_open`] whether it is open. Menu
//! text geometry reuses `crate::ui_layout::menu_row`.
//!
//! Event payloads the TS handler never reads stay host-side:
//! grapple-cable geometry, scoreboard `totals`/`layout`, score-row
//! `slot`/team/carried facts, score-log `victim`/`seconds` and HUD
//! `layout`.

use std::collections::HashMap;

use crate::ui_layout::Rect;

/// Match menu id (`menu:application:match`).
pub const Q2_MATCH_MENU: &str = "menu:application:match";

/// Command a CTF menu action dispatches (`["ctf-menu", action]`).
pub const CTF_MENU_COMMAND: &str = "ctf-menu";

/// Command an admin-setting edit dispatches (`["ctf-settings", key, value]`).
pub const CTF_SETTINGS_COMMAND: &str = "ctf-settings";

/// CTF menu actions (`Q2CtfMenuAction`, TS declaration order).
pub const CTF_MENU_ACTIONS: [&str; 12] = [
    "join-red",
    "join-blue",
    "observer",
    "chase",
    "credits",
    "match",
    "ready",
    "notready",
    "admin-settings",
    "admin-start",
    "admin-cancel",
    "close",
];

/// HUD prompt (`HudPrompt`: `{ action, binding: "", icon: null }`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchPrompt {
    pub action: String,
    pub binding: String,
    pub icon: Option<String>,
}

/// Prompt for one assembled HUD value (`values.map(...)` in TS).
pub fn match_prompt(action: String) -> MatchPrompt {
    MatchPrompt {
        action,
        binding: String::new(),
        icon: None,
    }
}

/// One scoreboard row (`Q2CtfScoreRow`/`LmctfScoreRow` fields the UI reads).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchScoreRow {
    pub name: String,
    pub score: i64,
    pub ping: i64,
}

/// CTF HUD flag state (`"base" | "dropped" | "taken"`).
#[derive(Clone, Debug, PartialEq)]
pub enum MatchFlagState {
    Base,
    Dropped,
    Taken,
}

/// Resolved menu entry (`{ label, command }` served to `menu()` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchMenuEntry {
    pub label: String,
    pub command: Option<Vec<String>>,
}

/// CTF menu entry (`{ label, action: Q2CtfMenuAction | null }`).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfMenuEntry {
    pub label: String,
    pub action: Option<String>,
}

/// LMCTF menu entry (`{ label, command: string | null }`).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfMenuEntry {
    pub label: String,
    pub command: Option<String>,
}

/// One admin setting (`Q2CtfAdminSettings` field, declaration order).
#[derive(Clone, Debug, PartialEq)]
pub struct AdminSetting {
    pub key: &'static str,
    pub value: AdminSettingValue,
}

/// Admin setting value (`boolean | number | string` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum AdminSettingValue {
    Boolean(bool),
    Number(i64),
    Text(String),
}

/// Admin settings (`Q2CtfAdminSettings` in `ctf/match.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchAdminSettings {
    pub match_minutes: i64,
    pub setup_minutes: i64,
    pub start_seconds: i64,
    pub weapons_stay: bool,
    pub instant_items: bool,
    pub quad_drop: bool,
    pub instant_weapons: bool,
    pub match_lock: bool,
}

impl MatchAdminSettings {
    /// Ordered entries (`Object.entries({ ...settings })` in TS).
    pub fn entries(&self) -> Vec<AdminSetting> {
        vec![
            AdminSetting {
                key: "matchMinutes",
                value: AdminSettingValue::Number(self.match_minutes),
            },
            AdminSetting {
                key: "setupMinutes",
                value: AdminSettingValue::Number(self.setup_minutes),
            },
            AdminSetting {
                key: "startSeconds",
                value: AdminSettingValue::Number(self.start_seconds),
            },
            AdminSetting {
                key: "weaponsStay",
                value: AdminSettingValue::Boolean(self.weapons_stay),
            },
            AdminSetting {
                key: "instantItems",
                value: AdminSettingValue::Boolean(self.instant_items),
            },
            AdminSetting {
                key: "quadDrop",
                value: AdminSettingValue::Boolean(self.quad_drop),
            },
            AdminSetting {
                key: "instantWeapons",
                value: AdminSettingValue::Boolean(self.instant_weapons),
            },
            AdminSetting {
                key: "matchLock",
                value: AdminSettingValue::Boolean(self.match_lock),
            },
        ]
    }
}

/// CTF match event (`Q2CtfEvent` subset handled by `Q2MatchUi`).
#[derive(Clone, Debug, PartialEq)]
pub enum CtfMatchEvent {
    GrappleCable {
        actor: String,
    },
    MatchStatus {
        text: String,
    },
    Scoreboard {
        actor: String,
        red: Vec<MatchScoreRow>,
        blue: Vec<MatchScoreRow>,
        spectators: Vec<MatchScoreRow>,
        captures: [i64; 2],
    },
    Hud {
        actor: String,
        captures: [i64; 2],
        flag_states: [MatchFlagState; 2],
        team: i64,
        carried_flag: Option<i64>,
        tech: Option<String>,
        id_target: Option<String>,
        blink_team: Option<i64>,
        match_text: String,
    },
    Menu {
        actor: String,
        title: String,
        entries: Vec<CtfMenuEntry>,
    },
    AdminSettings {
        actor: String,
        settings: MatchAdminSettings,
    },
}

/// LMCTF match event (`LmctfEvent` subset handled by `Q2MatchUi`).
#[derive(Clone, Debug, PartialEq)]
pub enum LmctfMatchEvent {
    GrappleCable {
        actor: String,
    },
    ScoreLog {
        actor: String,
        name: String,
        amount: i64,
    },
    Scoreboard {
        actor: String,
        rows: Vec<MatchScoreRow>,
    },
    Hud {
        actor: String,
        team: i64,
        carried_flag: bool,
        rune: Option<String>,
    },
    Menu {
        actor: String,
        title: String,
        entries: Vec<LmctfMenuEntry>,
    },
}

/// Composition event (`Extract<Q2CompositionEvent, { kind: "ctf" | "lmctf" }>`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MatchEvent {
    Ctf(CtfMatchEvent),
    Lmctf(LmctfMatchEvent),
}

impl Q2MatchEvent {
    /// Owning actor (`"actor" in event` in TS); `None` always processes.
    pub fn actor(&self) -> Option<&str> {
        match self {
            Q2MatchEvent::Ctf(event) => match event {
                CtfMatchEvent::MatchStatus { .. } => None,
                CtfMatchEvent::GrappleCable { actor } => Some(actor),
                CtfMatchEvent::Scoreboard { actor, .. }
                | CtfMatchEvent::Hud { actor, .. }
                | CtfMatchEvent::Menu { actor, .. }
                | CtfMatchEvent::AdminSettings { actor, .. } => Some(actor),
            },
            Q2MatchEvent::Lmctf(event) => match event {
                LmctfMatchEvent::GrappleCable { actor }
                | LmctfMatchEvent::ScoreLog { actor, .. }
                | LmctfMatchEvent::Scoreboard { actor, .. }
                | LmctfMatchEvent::Hud { actor, .. }
                | LmctfMatchEvent::Menu { actor, .. } => Some(actor),
            },
        }
    }
}

/// One menu control (`UiControl` button/toggle/text-entry subset).
/// Every control carries the TS `enabled`/`visible` pair; the host
/// gates activation on both, like the TS controller's `enabled()`.
#[derive(Clone, Debug, PartialEq)]
pub enum MatchControl {
    Button {
        id: String,
        label: String,
        rect: Rect,
        enabled: bool,
        visible: bool,
        command: Option<Vec<String>>,
    },
    Toggle {
        id: String,
        label: String,
        rect: Rect,
        enabled: bool,
        visible: bool,
        key: String,
        checked: bool,
    },
    TextEntry {
        id: String,
        label: String,
        rect: Rect,
        enabled: bool,
        visible: bool,
        key: String,
        text: String,
        maximum_length: usize,
    },
}

impl MatchControl {
    pub fn id(&self) -> &str {
        match self {
            MatchControl::Button { id, .. }
            | MatchControl::Toggle { id, .. }
            | MatchControl::TextEntry { id, .. } => id,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            MatchControl::Button { label, .. }
            | MatchControl::Toggle { label, .. }
            | MatchControl::TextEntry { label, .. } => label,
        }
    }

    pub fn rect(&self) -> &Rect {
        match self {
            MatchControl::Button { rect, .. }
            | MatchControl::Toggle { rect, .. }
            | MatchControl::TextEntry { rect, .. } => rect,
        }
    }

    /// Focus/action gate (`control.enabled && control.visible` in TS).
    pub fn is_actionable(&self) -> bool {
        match self {
            MatchControl::Button {
                enabled, visible, ..
            }
            | MatchControl::Toggle {
                enabled, visible, ..
            }
            | MatchControl::TextEntry {
                enabled, visible, ..
            } => *enabled && *visible,
        }
    }
}

/// One match menu definition (`{ id, title, fullScreen, controls }`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchMenu {
    pub id: &'static str,
    pub title: String,
    pub full_screen: bool,
    pub controls: Vec<MatchControl>,
}

/// Command the host executes (`command(name, args)` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchCommand {
    pub name: String,
    pub args: Vec<String>,
}

/// Controller call the host dispatches, in TS order. All carry the
/// [`Q2_MATCH_MENU`] id; `DisposeMenu` runs the `register` disposer
/// (`disposeMenu?.()`), which also pops the menu if it is stacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchUiEffect {
    CloseAll,
    DisposeMenu,
    RegisterMenu,
    OpenMenu,
}

/// Scoreboard row label (`${name}   ${score}   ${ping} ms`).
pub fn scoreboard_row_label(row: &MatchScoreRow) -> String {
    format!("{}   {}   {} ms", row.name, row.score, row.ping)
}

/// Scoreboard title (`Red X - Blue Y` for CTF, else `Scores`).
pub fn scoreboard_title(captures: Option<[i64; 2]>) -> String {
    match captures {
        Some([red, blue]) => format!("Red {red} - Blue {blue}"),
        None => "Scores".to_string(),
    }
}

/// Tech display name (`item_tech1..4` table in TS).
pub fn tech_display_name(tech: &str) -> Option<&'static str> {
    match tech {
        "item_tech1" => Some("Disruptor Shield"),
        "item_tech2" => Some("Power Amplifier"),
        "item_tech3" => Some("Time Accel"),
        "item_tech4" => Some("AutoDoc"),
        _ => None,
    }
}

/// Team display name (`1 => Red, 2 => Blue`, else `Spectator`).
pub fn team_display_name(team: i64) -> &'static str {
    match team {
        1 => "Red",
        2 => "Blue",
        _ => "Spectator",
    }
}

/// Blink team name (`blinkTeam === 1 ? "Red" : "Blue"` in TS).
pub fn blink_team_name(team: i64) -> &'static str {
    if team == 1 {
        "Red"
    } else {
        "Blue"
    }
}

/// Flag-state word (`flagStates` interpolation in TS).
pub fn flag_state_name(state: &MatchFlagState) -> &'static str {
    match state {
        MatchFlagState::Base => "base",
        MatchFlagState::Dropped => "dropped",
        MatchFlagState::Taken => "taken",
    }
}

/// Resolved CTF entry command (`action === null ? null : ["ctf-menu", action]`).
pub fn ctf_menu_command(action: Option<&str>) -> Option<Vec<String>> {
    action.map(|action| vec![CTF_MENU_COMMAND.to_string(), action.to_string()])
}

/// Resolved LMCTF entry command (`command === null ? null : command.split(/\s+/u)`).
pub fn lmctf_menu_command(command: Option<&str>) -> Option<Vec<String>> {
    command.map(js_split_whitespace)
}

/// JS `\s` membership (`\t\n\v\f\r`, space and Unicode spaces incl. `FEFF`).
fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JS `command.split(/\s+/u)` (`menu` LMCTF entries in TS).
pub fn js_split_whitespace(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![text.to_string()];
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_space = false;
    for ch in text.chars() {
        if is_js_whitespace(ch) {
            if !in_space {
                parts.push(current.clone());
                current.clear();
            }
            in_space = true;
        } else {
            current.push(ch);
            in_space = false;
        }
    }
    parts.push(current);
    parts
}

/// Admin label (`key.replace(/([A-Z])/gu, " $1")` + first-letter caps).
pub fn admin_setting_label(key: &str) -> String {
    let mut spaced = String::new();
    for ch in key.chars() {
        if ch.is_ascii_uppercase() {
            spaced.push(' ');
            spaced.push(ch);
        } else {
            spaced.push(ch);
        }
    }
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// `Q2MatchUi` in TS: prompt/name state plus menu/print/command/effect queues.
pub struct Q2MatchUi {
    actor: String,
    names: HashMap<String, String>,
    menu_registered: bool,
    menu_open: bool,
    pub prompts: Vec<MatchPrompt>,
    pub current_menu: Option<MatchMenu>,
    pub prints: Vec<String>,
    pub commands: Vec<MatchCommand>,
    pub effects: Vec<MatchUiEffect>,
}

impl Q2MatchUi {
    pub fn new(actor: String) -> Self {
        Self {
            actor,
            names: HashMap::new(),
            menu_registered: false,
            menu_open: false,
            prompts: Vec::new(),
            current_menu: None,
            prints: Vec::new(),
            commands: Vec::new(),
            effects: Vec::new(),
        }
    }

    pub fn name(&mut self, actor: &str, name: &str) {
        self.names.insert(actor.to_string(), name.to_string());
    }

    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Whether a definition is registered (`disposeMenu !== null` in TS).
    pub fn menu_registered(&self) -> bool {
        self.menu_registered
    }

    /// Whether the registered menu is open (top of the host stack).
    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    /// Definition to draw (`current_menu` while open, else `None`).
    pub fn open_menu(&self) -> Option<&MatchMenu> {
        if self.menu_open {
            self.current_menu.as_ref()
        } else {
            None
        }
    }

    pub fn drain_prints(&mut self) -> Vec<String> {
        std::mem::take(&mut self.prints)
    }

    pub fn drain_commands(&mut self) -> Vec<MatchCommand> {
        std::mem::take(&mut self.commands)
    }

    pub fn drain_effects(&mut self) -> Vec<MatchUiEffect> {
        std::mem::take(&mut self.effects)
    }

    /// `close()` in TS: dispose the registration, keep prompts/names.
    pub fn close(&mut self) {
        if self.menu_registered {
            self.effects.push(MatchUiEffect::DisposeMenu);
        }
        self.menu_registered = false;
        self.menu_open = false;
        self.current_menu = None;
    }

    /// Register + open (`closeAll`, `disposeMenu?.()`, `register`, `openMenu`).
    fn register_menu(&mut self, menu: MatchMenu) {
        self.effects.push(MatchUiEffect::CloseAll);
        if self.menu_registered {
            self.effects.push(MatchUiEffect::DisposeMenu);
        }
        self.effects.push(MatchUiEffect::RegisterMenu);
        self.current_menu = Some(menu);
        self.menu_registered = true;
        self.effects.push(MatchUiEffect::OpenMenu);
        self.menu_open = true;
    }

    fn menu(&mut self, title: String, entries: Vec<MatchMenuEntry>) {
        let controls = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| MatchControl::Button {
                id: format!("ui:match:{index}"),
                label: entry.label,
                rect: crate::ui_layout::menu_row(index + 1, None, None, None, None),
                enabled: entry.command.is_some(),
                visible: true,
                command: entry.command,
            })
            .collect::<Vec<_>>();
        self.register_menu(MatchMenu {
            id: Q2_MATCH_MENU,
            title,
            full_screen: true,
            controls,
        });
    }

    fn command(&mut self, name: &str, args: Vec<String>) -> MatchCommand {
        let queued = MatchCommand {
            name: name.to_string(),
            args,
        };
        self.commands.push(queued.clone());
        queued
    }

    /// Button activation (`activate` in TS): close-all, then run command.
    /// A `None`/empty command still closes (the admin `Close` button);
    /// the registration survives, as in TS. Host gates on
    /// [`MatchControl::is_actionable`] before dispatching.
    pub fn activate(&mut self, control: &MatchControl) -> Option<MatchCommand> {
        let command = match control {
            MatchControl::Button { command, .. } => command.clone(),
            _ => return None,
        };
        self.effects.push(MatchUiEffect::CloseAll);
        self.menu_open = false;
        let (name, args) = command?
            .split_first()
            .map(|(name, rest)| (name.clone(), rest.to_vec()))?;
        Some(self.command(&name, args))
    }

    /// Toggle change (`ctf-settings` boolean in TS).
    pub fn toggle(&mut self, key: &str, checked: bool) -> MatchCommand {
        self.command(
            CTF_SETTINGS_COMMAND,
            vec![key.to_string(), checked.to_string()],
        )
    }

    /// Toggle change through its control (`change` closure in TS).
    pub fn toggle_control(
        &mut self,
        control: &MatchControl,
        checked: bool,
    ) -> Option<MatchCommand> {
        match control {
            MatchControl::Toggle { key, .. } => Some(self.toggle(&key.clone(), checked)),
            _ => None,
        }
    }

    /// Text submit (`ctf-settings` string in TS).
    pub fn submit(&mut self, key: &str, text: &str) -> MatchCommand {
        self.command(
            CTF_SETTINGS_COMMAND,
            vec![key.to_string(), text.to_string()],
        )
    }

    /// Text submit through its control (`submit` closure in TS).
    pub fn submit_control(&mut self, control: &MatchControl, text: &str) -> Option<MatchCommand> {
        match control {
            MatchControl::TextEntry { key, .. } => Some(self.submit(&key.clone(), text)),
            _ => None,
        }
    }

    /// Text change (`change: () => undefined` in TS): never commands.
    pub fn change_control(&mut self, control: &MatchControl, _text: &str) -> Option<MatchCommand> {
        match control {
            MatchControl::TextEntry { .. } => None,
            _ => None,
        }
    }

    /// `receive` in TS (`Extract<Q2CompositionEvent, ...>` switch).
    pub fn receive(&mut self, source: &Q2MatchEvent) {
        if let Some(actor) = source.actor() {
            if actor != self.actor {
                return;
            }
        }
        match source {
            Q2MatchEvent::Ctf(event) => self.receive_ctf(event),
            Q2MatchEvent::Lmctf(event) => self.receive_lmctf(event),
        }
    }

    fn receive_ctf(&mut self, event: &CtfMatchEvent) {
        match event {
            CtfMatchEvent::GrappleCable { .. } => {}
            CtfMatchEvent::MatchStatus { text } => self.prints.push(text.clone()),
            CtfMatchEvent::Hud {
                captures,
                flag_states,
                team,
                carried_flag,
                tech,
                id_target,
                blink_team,
                match_text,
                ..
            } => {
                let mut values = vec![team_display_name(*team).to_string()];
                values.push(format!(
                    "Red {} ({})",
                    captures[0],
                    flag_state_name(&flag_states[0])
                ));
                values.push(format!(
                    "Blue {} ({})",
                    captures[1],
                    flag_state_name(&flag_states[1])
                ));
                if let Some(tech) = tech {
                    if let Some(name) = tech_display_name(tech) {
                        values.push(name.to_string());
                    }
                }
                if !match_text.is_empty() {
                    values.push(match_text.clone());
                }
                if let Some(target) = id_target {
                    if let Some(name) = self.names.get(target) {
                        values.push(name.clone());
                    }
                }
                if let Some(blink) = blink_team {
                    values.push(format!("{} captured the flag", blink_team_name(*blink)));
                }
                // `if (event.carriedFlag)` in TS: `null` and `0` are falsy.
                if matches!(carried_flag, Some(flag) if *flag != 0) {
                    values.push("Carrying flag".to_string());
                }
                self.prompts = values.into_iter().map(match_prompt).collect();
            }
            CtfMatchEvent::Scoreboard {
                red,
                blue,
                spectators,
                captures,
                ..
            } => {
                let rows: Vec<MatchScoreRow> = red
                    .iter()
                    .chain(blue.iter())
                    .chain(spectators.iter())
                    .cloned()
                    .collect();
                let title = scoreboard_title(Some(*captures));
                let mut entries = rows
                    .iter()
                    .map(|row| MatchMenuEntry {
                        label: scoreboard_row_label(row),
                        command: None,
                    })
                    .collect::<Vec<_>>();
                entries.push(MatchMenuEntry {
                    label: "Close".to_string(),
                    command: Some(vec!["score".to_string()]),
                });
                self.menu(title, entries);
            }
            CtfMatchEvent::Menu { title, entries, .. } => {
                let entries = entries
                    .iter()
                    .map(|entry| MatchMenuEntry {
                        label: entry.label.clone(),
                        command: ctf_menu_command(entry.action.as_deref()),
                    })
                    .collect::<Vec<_>>();
                self.menu(title.clone(), entries);
            }
            CtfMatchEvent::AdminSettings { settings, .. } => {
                let mut controls = Vec::new();
                for (index, setting) in settings.entries().iter().enumerate() {
                    let rect = crate::ui_layout::menu_row(index + 1, None, None, None, None);
                    let id = format!("ui:match:{}", setting.key);
                    let label = admin_setting_label(setting.key);
                    let key = setting.key.to_string();
                    match &setting.value {
                        AdminSettingValue::Boolean(checked) => {
                            controls.push(MatchControl::Toggle {
                                id,
                                label,
                                rect,
                                enabled: true,
                                visible: true,
                                key,
                                checked: *checked,
                            })
                        }
                        AdminSettingValue::Number(value) => {
                            controls.push(MatchControl::TextEntry {
                                id,
                                label,
                                rect,
                                enabled: true,
                                visible: true,
                                key,
                                text: value.to_string(),
                                maximum_length: 8,
                            })
                        }
                        AdminSettingValue::Text(value) => controls.push(MatchControl::TextEntry {
                            id,
                            label,
                            rect,
                            enabled: true,
                            visible: true,
                            key,
                            text: value.clone(),
                            maximum_length: 8,
                        }),
                    }
                }
                controls.push(MatchControl::Button {
                    id: "ui:match:close".to_string(),
                    label: "Close".to_string(),
                    rect: crate::ui_layout::menu_row(10, None, None, None, None),
                    enabled: true,
                    visible: true,
                    command: None,
                });
                self.register_menu(MatchMenu {
                    id: Q2_MATCH_MENU,
                    title: "Match settings".to_string(),
                    full_screen: true,
                    controls,
                });
            }
        }
    }

    fn receive_lmctf(&mut self, event: &LmctfMatchEvent) {
        match event {
            LmctfMatchEvent::GrappleCable { .. } => {}
            LmctfMatchEvent::ScoreLog { name, amount, .. } => {
                let prefix = if *amount > 0 { "+" } else { "" };
                self.prints.push(format!("{name}: {prefix}{amount}\n"));
            }
            LmctfMatchEvent::Hud {
                team,
                carried_flag,
                rune,
                ..
            } => {
                let mut values = vec![team_display_name(*team).to_string()];
                if let Some(rune) = rune {
                    values.push(format!("{rune} artifact"));
                }
                if *carried_flag {
                    values.push("Carrying flag".to_string());
                }
                self.prompts = values.into_iter().map(match_prompt).collect();
            }
            LmctfMatchEvent::Scoreboard { rows, .. } => {
                let title = scoreboard_title(None);
                let mut entries = rows
                    .iter()
                    .map(|row| MatchMenuEntry {
                        label: scoreboard_row_label(row),
                        command: None,
                    })
                    .collect::<Vec<_>>();
                entries.push(MatchMenuEntry {
                    label: "Close".to_string(),
                    command: Some(vec!["score".to_string()]),
                });
                self.menu(title, entries);
            }
            LmctfMatchEvent::Menu { title, entries, .. } => {
                let entries = entries
                    .iter()
                    .map(|entry| MatchMenuEntry {
                        label: entry.label.clone(),
                        command: lmctf_menu_command(entry.command.as_deref()),
                    })
                    .collect::<Vec<_>>();
                self.menu(title.clone(), entries);
            }
        }
    }
}
