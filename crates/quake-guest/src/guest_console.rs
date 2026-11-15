// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest console filtering.
//! Port of `src/compat/q2/guest-console.ts` (`filterGuestConsole`):
//! a game module gets only the commands real modules need.

/// Filtered guest console commands and refused command names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilteredGuestConsole {
    pub text: String,
    pub refused: Vec<String>,
}

fn allowed(command: &str) -> bool {
    matches!(
        command,
        "map" | "gamemap" | "kick" | "say" | "echo" | "exec" | "wait"
    )
}

/// `filterGuestConsole`.
pub fn filter_guest_console(text: &str) -> FilteredGuestConsole {
    let mut commands = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in text.chars() {
        if character == '"' {
            quoted = !quoted;
        }
        if (character == ';' && !quoted) || character == '\n' {
            commands.push(current);
            current = String::new();
            quoted = false;
            continue;
        }
        current.push(character);
    }
    commands.push(current);

    let mut kept = Vec::new();
    let mut refused = Vec::new();
    for command in commands {
        let name = command
            .trim()
            .split_whitespace()
            .next()
            .map(str::to_lowercase)
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if allowed(&name) {
            kept.push(command.trim().to_string());
        } else {
            refused.push(name);
        }
    }

    FilteredGuestConsole {
        text: if kept.is_empty() {
            String::new()
        } else {
            format!("{}\n", kept.join("\n"))
        },
        refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_commands_survive_case_insensitive_names() {
        let filtered = filter_guest_console("MAP title.bsp\necho hello; RCON quit; say \"a; b\"; bind x y; exec cfg.cfg");
        assert_eq!(filtered.text, "MAP title.bsp\necho hello\nsay \"a; b\"\nexec cfg.cfg\n");
        assert_eq!(filtered.refused, ["rcon", "bind"]);
    }

    #[test]
    fn refused_only_returns_empty_text() {
        let filtered = filter_guest_console("quit\nset password 1");
        assert_eq!(filtered.text, "");
        assert_eq!(filtered.refused, ["quit", "set"]);
    }

    #[test]
    fn empty_commands_are_skipped() {
        let filtered = filter_guest_console("  \n; \necho ok; ;");
        assert_eq!(filtered.text, "echo ok\n");
        assert!(filtered.refused.is_empty());
    }
}
