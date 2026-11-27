// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest console filtering.
//! Pure core of `src/compat/q2/guest-console.ts`
//! (`filterGuestConsole`): `AddCommandString` runs with server-console
//! authority, so a game module only gets the commands real modules
//! need (`map`, `gamemap`, `kick`, `say`, `echo`, `exec`, `wait`).
//! `quit`, `rcon_*`, `set*`, `bind`, `alias` and the rest are dropped.

/// Permitted console commands.
pub const GUEST_CONSOLE_ALLOWED: &[&str] =
    &["map", "gamemap", "kick", "say", "echo", "exec", "wait"];

/// Filters guest console text into permitted commands and refused names.
pub fn filter_guest_console(text: &str) -> (String, Vec<String>) {
    let mut commands: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in text.chars() {
        if character == '"' {
            quoted = !quoted;
        }
        if (character == ';' && !quoted) || character == '\n' {
            commands.push(std::mem::take(&mut current));
            quoted = false;
            continue;
        }
        current.push(character);
    }
    commands.push(current);
    let mut kept: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for command in commands {
        let trimmed = command.trim();
        let name = trimmed
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase();
        if name.is_empty() {
            continue;
        }
        if GUEST_CONSOLE_ALLOWED.contains(&name.as_str()) {
            kept.push(trimmed.to_string());
        } else {
            refused.push(name);
        }
    }
    let text = if kept.is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.join("\n"))
    };
    (text, refused)
}
