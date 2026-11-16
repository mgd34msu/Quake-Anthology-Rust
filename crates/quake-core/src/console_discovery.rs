
// ---------------------------------------------------------------------------
// Console discovery help
// ---------------------------------------------------------------------------
//
// Port of `findConsoleEntries`/`consoleEntryHelp`
// (`console/discovery.ts`): search by folded name/summary/usage and render
// the help lines. `queryConsoleEntries` needs the CommandBuffer host.

use crate::command_text::ascii_fold;

/// Console discovery entry (subset of `ConsoleDiscoveryEntry`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConsoleDiscoveryEntry {
    pub name: String,
    pub kind: String,
    pub summary: Option<String>,
    pub usage: Option<String>,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub allowed_values: Option<Vec<String>>,
    pub examples: Vec<String>,
}

/// `findConsoleEntries`: folded haystack contains folded query.
pub fn find_console_entries(entries: &[ConsoleDiscoveryEntry], text: &str) -> Vec<ConsoleDiscoveryEntry> {
    let query = ascii_fold(text);
    entries
        .iter()
        .filter(|entry| {
            let haystack = format!(
                "{} {} {}",
                entry.name,
                entry.summary.as_deref().unwrap_or(""),
                entry.usage.as_deref().unwrap_or("")
            );
            ascii_fold(&haystack).contains(&query)
        })
        .cloned()
        .collect()
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

/// `consoleEntryHelp`: the canonical multi-line help rendering.
pub fn console_entry_help(entry: &ConsoleDiscoveryEntry) -> Vec<String> {
    let mut lines = vec![
        format!("{} ({})", entry.name, entry.kind),
        entry.summary.clone().unwrap_or_else(|| "No description registered.".to_string()),
        format!("Usage: {}", entry.usage.as_deref().unwrap_or("not documented")),
    ];
    if entry.kind == "cvar" {
        lines.push(format!("Current: {}", json_string(&entry.value)));
        lines.push(format!("Default: {}", json_string(&entry.reset_value)));
        if let Some(latched) = &entry.latched_value {
            lines.push(format!("Pending: {}", json_string(latched)));
        }
    } else if entry.kind == "alias" {
        lines.push(format!("Expands to: {}", entry.value.trim_end()));
    }
    if let Some(allowed) = &entry.allowed_values {
        lines.push(format!("Allowed values: {}", allowed.join(", ")));
    }
    for example in &entry.examples {
        lines.push(format!("Example: {example}"));
    }
    lines
}

#[cfg(test)]
mod tests_disc {
    use super::*;

    fn entries() -> Vec<ConsoleDiscoveryEntry> {
        vec![
            ConsoleDiscoveryEntry { name: "map".into(), kind: "command".into(), summary: Some("Start a map".into()), usage: Some("map <name>".into()), ..Default::default() },
            ConsoleDiscoveryEntry { name: "sv_map".into(), kind: "cvar".into(), value: "e1".into(), reset_value: "e1".into(), ..Default::default() },
        ]
    }

    #[test]
    fn find() {
        assert_eq!(find_console_entries(&entries(), "MAP").len(), 2);
        assert_eq!(find_console_entries(&entries(), "start a map").len(), 1);
        assert_eq!(find_console_entries(&entries(), "nothing-here").len(), 0);
    }

    #[test]
    fn help() {
        let lines = console_entry_help(&entries()[0]);
        assert_eq!(lines[0], "map (command)");
        assert_eq!(lines[1], "Start a map");
        assert_eq!(lines[2], "Usage: map <name>");
        let cvar = console_entry_help(&entries()[1]);
        assert!(cvar.iter().any(|line| line == "Current: \"e1\""));
        assert!(cvar.iter().any(|line| line == "Default: \"e1\""));
    }
}
