// NEEDS-LIB-REGISTRATION: pub mod app_q2_match_ui; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 match UI live layer.
//! Port of `src/app/bootstrap/q2-match-ui.ts` (`Q2MatchUi`).
//!
//! The host supplies `ctf`/`lmctf` composition events, the command/print
//! sinks and the menu controller. This module owns actor filtering,
//! prompt assembly, score-log/match-status printing, scoreboard/menu/
//! admin-settings definitions and `ctf-settings`/`ctf-menu` command
//! mapping. Menu text geometry reuses `crate::ui_layout::menu_row`.

use std::collections::HashMap;

use crate::ui_layout::Rect;

/// Match menu id (`menu:application:match`).
pub const Q2_MATCH_MENU: &str = "menu:application:match";

/// HUD prompt (`HudPrompt` subset served by `prompts`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchPrompt {
    pub action: String,
}

/// One scoreboard row (`Q2CtfScoreRow` subset used by the UI).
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

/// CTF menu action (`Q2CtfMenuAction`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchMenuEntry {
    pub label: String,
    pub command: Option<Vec<String>>,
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

/// CTF match event (`Q2CtfEvent` subset handled by `Q2MatchUi`).
#[derive(Clone, Debug, PartialEq)]
pub enum CtfMatchEvent {
    GrappleCable { actor: String },
    MatchStatus { text: String },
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
    Menu { actor: String, title: String, entries: Vec<MatchMenuEntry> },
    AdminSettings { actor: String, settings: Vec<AdminSetting> },
}

/// LMCTF match event (`LmctfEvent` subset handled by `Q2MatchUi`).
#[derive(Clone, Debug, PartialEq)]
pub enum LmctfMatchEvent {
    GrappleCable { actor: String },
    ScoreLog { actor: String, name: String, amount: i64 },
    Scoreboard { actor: String, rows: Vec<MatchScoreRow> },
    Hud {
        actor: String,
        team: i64,
        carried_flag: bool,
        rune: Option<String>,
    },
    Menu { actor: String, title: String, entries: Vec<MatchMenuEntry> },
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
#[derive(Clone, Debug, PartialEq)]
pub enum MatchControl {
    Button { id: String, label: String, rect: Rect, enabled: bool, command: Option<Vec<String>> },
    Toggle { id: String, label: String, rect: Rect, checked: bool },
    TextEntry { id: String, label: String, rect: Rect, text: String, maximum_length: usize },
}

/// One match menu definition (`{ id, title, fullScreen, controls }`).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchMenu {
    pub title: String,
    pub controls: Vec<MatchControl>,
}

/// Command the host executes (`command(name, args)` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchCommand {
    pub name: String,
    pub args: Vec<String>,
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

/// JS `command.split(/\s+/u)` (`menu` LMCTF entries in TS).
pub fn js_split_whitespace(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![text.to_string()];
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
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
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// `Q2MatchUi` in TS: prompt/name state plus menu/print/command queues.
pub struct Q2MatchUi {
    actor: String,
    names: HashMap<String, String>,
    pub prompts: Vec<MatchPrompt>,
    pub current_menu: Option<MatchMenu>,
    pub prints: Vec<String>,
    pub commands: Vec<MatchCommand>,
}

impl Q2MatchUi {
    pub fn new(actor: String) -> Self {
        Self { actor, names: HashMap::new(), prompts: Vec::new(), current_menu: None, prints: Vec::new(), commands: Vec::new() }
    }

    pub fn name(&mut self, actor: &str, name: &str) {
        self.names.insert(actor.to_string(), name.to_string());
    }

    pub fn actor(&self) -> &str {
        &self.actor
    }

    pub fn drain_prints(&mut self) -> Vec<String> {
        std::mem::take(&mut self.prints)
    }

    pub fn drain_commands(&mut self) -> Vec<MatchCommand> {
        std::mem::take(&mut self.commands)
    }

    pub fn close(&mut self) {
        self.current_menu = None;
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
                command: entry.command,
            })
            .collect::<Vec<_>>();
        self.current_menu = Some(MatchMenu { title, controls });
    }

    fn command(&mut self, name: &str, args: Vec<String>) {
        self.commands.push(MatchCommand { name: name.to_string(), args });
    }

    /// Button activation (`activate` in TS): close-all, then run command.
    pub fn activate(&mut self, control: &MatchControl) -> Option<MatchCommand> {
        let command = match control {
            MatchControl::Button { command, .. } => command.clone()?,
            _ => return None,
        };
        self.current_menu = None;
        let (name, args) = match command.split_first() {
            Some((name, rest)) => (name.clone(), rest.to_vec()),
            None => return None,
        };
        self.command(&name, args);
        Some(MatchCommand { name, args: self.commands.last().map(|queued| queued.args.clone()).unwrap_or_default() })
    }

    /// Toggle change (`ctf-settings` boolean in TS).
    pub fn toggle(&mut self, key: &str, checked: bool) {
        self.command("ctf-settings", vec![key.to_string(), checked.to_string()]);
    }

    /// Text submit (`ctf-settings` string in TS).
    pub fn submit(&mut self, key: &str, text: &str) {
        self.command("ctf-settings", vec![key.to_string(), text.to_string()]);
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
            CtfMatchEvent::Hud { captures, flag_states, team, carried_flag, tech, id_target, blink_team, match_text, .. } => {
                let mut values = vec![team_display_name(*team).to_string()];
                let state_name = |state: &MatchFlagState| match state {
                    MatchFlagState::Base => "base",
                    MatchFlagState::Dropped => "dropped",
                    MatchFlagState::Taken => "taken",
                };
                values.push(format!("Red {} ({})", captures[0], state_name(&flag_states[0])));
                values.push(format!("Blue {} ({})", captures[1], state_name(&flag_states[1])));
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
                    values.push(format!("{} captured the flag", team_display_name(*blink)));
                }
                if carried_flag.is_some() {
                    values.push("Carrying flag".to_string());
                }
                self.prompts = values.into_iter().map(|action| MatchPrompt { action }).collect();
            }
            CtfMatchEvent::Scoreboard { red, blue, spectators, captures, .. } => {
                let rows: Vec<MatchScoreRow> = red.iter().chain(blue.iter()).chain(spectators.iter()).cloned().collect();
                let title = scoreboard_title(Some(*captures));
                let mut entries = rows.iter().map(|row| MatchMenuEntry { label: scoreboard_row_label(row), command: None }).collect::<Vec<_>>();
                entries.push(MatchMenuEntry { label: "Close".to_string(), command: Some(vec!["score".to_string()]) });
                self.menu(title, entries);
            }
            CtfMatchEvent::Menu { title, entries, .. } => {
                let entries = entries
                    .iter()
                    .map(|entry| MatchMenuEntry { label: entry.label.clone(), command: entry.command.clone() })
                    .collect::<Vec<_>>();
                self.menu(title.clone(), entries);
            }
            CtfMatchEvent::AdminSettings { settings, .. } => {
                let mut controls = Vec::new();
                for (index, setting) in settings.iter().enumerate() {
                    let rect = crate::ui_layout::menu_row(index + 1, None, None, None, None);
                    let id = format!("ui:match:{}", setting.key);
                    let label = admin_setting_label(setting.key);
                    match &setting.value {
                        AdminSettingValue::Boolean(checked) => controls.push(MatchControl::Toggle { id, label, rect, checked: *checked }),
                        AdminSettingValue::Number(value) => controls.push(MatchControl::TextEntry { id, label, rect, text: value.to_string(), maximum_length: 8 }),
                        AdminSettingValue::Text(value) => controls.push(MatchControl::TextEntry { id, label, rect, text: value.clone(), maximum_length: 8 }),
                    }
                }
                controls.push(MatchControl::Button {
                    id: "ui:match:close".to_string(),
                    label: "Close".to_string(),
                    rect: crate::ui_layout::menu_row(10, None, None, None, None),
                    enabled: true,
                    command: None,
                });
                self.current_menu = Some(MatchMenu { title: "Match settings".to_string(), controls });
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
            LmctfMatchEvent::Hud { team, carried_flag, rune, .. } => {
                let mut values = vec![team_display_name(*team).to_string()];
                if let Some(rune) = rune {
                    values.push(format!("{rune} artifact"));
                }
                if *carried_flag {
                    values.push("Carrying flag".to_string());
                }
                self.prompts = values.into_iter().map(|action| MatchPrompt { action }).collect();
            }
            LmctfMatchEvent::Scoreboard { rows, .. } => {
                let title = scoreboard_title(None);
                let mut entries = rows.iter().map(|row| MatchMenuEntry { label: scoreboard_row_label(row), command: None }).collect::<Vec<_>>();
                entries.push(MatchMenuEntry { label: "Close".to_string(), command: Some(vec!["score".to_string()]) });
                self.menu(title, entries);
            }
            LmctfMatchEvent::Menu { title, entries, .. } => {
                let entries = entries
                    .iter()
                    .map(|entry| MatchMenuEntry { label: entry.label.clone(), command: entry.command.clone() })
                    .collect::<Vec<_>>();
                self.menu(title.clone(), entries);
            }
        }
    }
}
