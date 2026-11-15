// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 client commands.
//! Port of `src/app/bootstrap/q2-client-commands.ts`
//! (`registerQ2ClientCommands`) over the `q2ClientCommands` table in
//! `src/content/q2/base/player/commands.ts`.
//!
//! Registration gating, the `help` -> `gamehelp` rename, and
//! unregister-on-release are real and tested. The `CommandBuffer`
//! stays behind the [`ClientCommandHost`] seam.

/// One `Q2ClientCommandDefinition` from `commands.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ClientCommandDefinition {
    pub name: &'static str,
    pub summary: &'static str,
    pub usage: &'static str,
    /// Playable during intermission.
    pub intermission: bool,
}

/// `q2ClientCommands` in `src/content/q2/base/player/commands.ts`.
pub const Q2_CLIENT_COMMANDS: &[Q2ClientCommandDefinition] = &[
    Q2ClientCommandDefinition { name: "say", summary: "Send a chat message.", usage: "say <message>", intermission: true },
    Q2ClientCommandDefinition { name: "say_team", summary: "Send chat to your team when model or skin teams are enabled.", usage: "say_team <message>", intermission: true },
    Q2ClientCommandDefinition { name: "players", summary: "List connected players sorted by score.", usage: "players", intermission: true },
    Q2ClientCommandDefinition { name: "playerlist", summary: "List connected players with time, ping, score, and spectator status.", usage: "playerlist", intermission: true },
    Q2ClientCommandDefinition { name: "score", summary: "Toggle the scoreboard.", usage: "score", intermission: true },
    Q2ClientCommandDefinition { name: "help", summary: "Toggle mission help, or show the deathmatch scoreboard.", usage: "help", intermission: true },
    Q2ClientCommandDefinition { name: "use", summary: "Use an inventory item or select a weapon by name.", usage: "use <item name>", intermission: false },
    Q2ClientCommandDefinition { name: "drop", summary: "Drop an inventory item by name.", usage: "drop <item name>", intermission: false },
    Q2ClientCommandDefinition { name: "inven", summary: "Toggle the inventory display.", usage: "inven", intermission: false },
    Q2ClientCommandDefinition { name: "invnext", summary: "Select the next usable item, or cycle chase targets.", usage: "invnext", intermission: false },
    Q2ClientCommandDefinition { name: "invprev", summary: "Select the previous usable item, or cycle chase targets.", usage: "invprev", intermission: false },
    Q2ClientCommandDefinition { name: "invnextw", summary: "Select the next weapon, or cycle chase targets.", usage: "invnextw", intermission: false },
    Q2ClientCommandDefinition { name: "invprevw", summary: "Select the previous weapon, or cycle chase targets.", usage: "invprevw", intermission: false },
    Q2ClientCommandDefinition { name: "invnextp", summary: "Select the next powerup, or cycle chase targets.", usage: "invnextp", intermission: false },
    Q2ClientCommandDefinition { name: "invprevp", summary: "Select the previous powerup, or cycle chase targets.", usage: "invprevp", intermission: false },
    Q2ClientCommandDefinition { name: "invuse", summary: "Use the selected inventory item.", usage: "invuse", intermission: false },
    Q2ClientCommandDefinition { name: "invdrop", summary: "Drop the selected inventory item.", usage: "invdrop", intermission: false },
    Q2ClientCommandDefinition { name: "weapprev", summary: "Select the previous available weapon.", usage: "weapprev", intermission: false },
    Q2ClientCommandDefinition { name: "weapnext", summary: "Select the next available weapon.", usage: "weapnext", intermission: false },
    Q2ClientCommandDefinition { name: "weaplast", summary: "Select the last weapon used.", usage: "weaplast", intermission: false },
    Q2ClientCommandDefinition { name: "kill", summary: "Kill yourself after the five-second respawn delay.", usage: "kill", intermission: false },
    Q2ClientCommandDefinition { name: "putaway", summary: "Close score, help, and inventory displays.", usage: "putaway", intermission: false },
    Q2ClientCommandDefinition { name: "wave", summary: "Play a gesture: 0 flipoff, 1 salute, 2 taunt, 3 wave, 4 point.", usage: "wave [0-4]", intermission: false },
    Q2ClientCommandDefinition { name: "god", summary: "Toggle invulnerability; deathmatch requires cheats.", usage: "god", intermission: false },
    Q2ClientCommandDefinition { name: "notarget", summary: "Toggle monster targeting immunity; deathmatch requires cheats.", usage: "notarget", intermission: false },
    Q2ClientCommandDefinition { name: "noclip", summary: "Toggle movement through walls; deathmatch requires cheats.", usage: "noclip", intermission: false },
    Q2ClientCommandDefinition { name: "give", summary: "Give items, health, weapons, ammo, or armor; deathmatch requires cheats.", usage: "give <all|health [amount]|weapons|ammo|armor|item name [amount]>", intermission: false },
    Q2ClientCommandDefinition { name: "target", summary: "Activate entities with the supplied target name; deathmatch requires cheats.", usage: "target <targetname>", intermission: false },
];

/// Registered console name: `help` is published as `gamehelp`.
pub fn registered_name(definition: &Q2ClientCommandDefinition) -> &'static str {
    if definition.name == "help" {
        "gamehelp"
    } else {
        definition.name
    }
}

/// `gamehelp` documentation carries the console-help pointer.
pub fn gamehelp_summary(summary: &str) -> String {
    format!("{summary} For console command help, use help <name>.")
}

/// Host seam for `CommandBuffer` registration.
pub trait ClientCommandHost {
    fn exists(&self, name: &str) -> bool;
    fn register(&mut self, name: &str) -> Result<(), String>;
    fn unregister(&mut self, name: &str);
}

/// `registerQ2ClientCommands`: registers every missing Q2 client
/// command for Q2 dialects only; returns the registered names.
pub fn register_q2_client_commands<H: ClientCommandHost>(host: &mut H, dialect: &str) -> Result<Vec<String>, String> {
    if dialect != "q2-classic" && dialect != "q2-rerelease" {
        return Ok(Vec::new());
    }
    let mut registered: Vec<String> = Vec::new();
    for definition in Q2_CLIENT_COMMANDS {
        let name = registered_name(definition);
        if host.exists(name) {
            continue;
        }
        host.register(name)?;
        registered.push(name.to_string());
    }
    Ok(registered)
}

/// Release half: unregister everything previously registered.
pub fn unregister_q2_client_commands<H: ClientCommandHost>(host: &mut H, registered: &[String]) {
    for name in registered {
        host.unregister(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Buffer {
        names: HashSet<String>,
    }

    impl Buffer {
        fn new() -> Self {
            Self {
                names: HashSet::new(),
            }
        }
    }

    impl ClientCommandHost for Buffer {
        fn exists(&self, name: &str) -> bool {
            self.names.contains(name)
        }
        fn register(&mut self, name: &str) -> Result<(), String> {
            self.names.insert(name.to_string());
            Ok(())
        }
        fn unregister(&mut self, name: &str) {
            self.names.remove(name);
        }
    }

    #[test]
    fn table_has_all_definitions() {
        assert_eq!(Q2_CLIENT_COMMANDS.len(), 28);
        assert!(Q2_CLIENT_COMMANDS.iter().any(|entry| entry.name == "wave" && entry.usage.contains("[0-4]")));
        assert!(Q2_CLIENT_COMMANDS.iter().any(|entry| entry.name == "give"));
    }

    #[test]
    fn help_registers_as_gamehelp() {
        let definition = Q2_CLIENT_COMMANDS.iter().find(|entry| entry.name == "help").unwrap();
        assert_eq!(registered_name(definition), "gamehelp");
        assert!(gamehelp_summary(definition.summary).contains("help <name>"));
        let other = Q2_CLIENT_COMMANDS.iter().find(|entry| entry.name == "say").unwrap();
        assert_eq!(registered_name(other), "say");
    }

    #[test]
    fn registers_only_for_q2_dialects() {
        let mut buffer = Buffer::new();
        assert!(register_q2_client_commands(&mut buffer, "q1-netquake").unwrap().is_empty());
        assert!(buffer.names.is_empty());
        let registered = register_q2_client_commands(&mut buffer, "q2-classic").unwrap();
        assert_eq!(registered.len(), Q2_CLIENT_COMMANDS.len());
        assert!(buffer.names.contains("gamehelp"));
        assert!(buffer.names.contains("wave"));
    }

    #[test]
    fn existing_names_are_skipped() {
        let mut buffer = Buffer::new();
        buffer.names.insert("say".to_string());
        let registered = register_q2_client_commands(&mut buffer, "q2-rerelease").unwrap();
        assert_eq!(registered.len(), Q2_CLIENT_COMMANDS.len() - 1);
        assert!(!registered.contains(&"say".to_string()));
    }

    #[test]
    fn unregister_releases_every_name() {
        let mut buffer = Buffer::new();
        let registered = register_q2_client_commands(&mut buffer, "q2-classic").unwrap();
        unregister_q2_client_commands(&mut buffer, &registered);
        assert!(buffer.names.is_empty());
    }
}
