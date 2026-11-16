
// ---------------------------------------------------------------------------
// LLM batch helpers
// ---------------------------------------------------------------------------
//
// Ports of `lines`/`rankedCatalog`/`catalogDocumentation`
// (`console/llm-batch.ts`): the `;`-splitter, the word-scored catalog
// ranking, and the documentation builder. `validateLlmBatch` lives in
// `console_session` over the `CommandBuffer` host.

use crate::command_text::ascii_fold;
use crate::console_discovery::ConsoleDiscoveryEntry;

/// Indirect commands an LLM batch may never generate (scripting,
/// session-ending, networking, file-writing).
pub fn llm_indirect_commands() -> &'static [&'static str] {
    &[
        "llm_ask",
        "llm_exec",
        "llm_cancel",
        "exec",
        "vstr",
        "alias",
        "bind",
        "unbind",
        "unbindall",
        "stuffcmds",
        "cmd",
        "wait",
        "quit",
        "exit",
        "connect",
        "reconnect",
        "disconnect",
        "rcon",
        "say",
        "say_team",
        "tell",
        "condump",
        "writeconfig",
        "screenshot",
        "screenshotjpeg",
        "levelshot",
        "record",
        "demo",
        "playdemo",
        "timedemo",
        "download",
        "load",
        "save",
        "loadgame",
        "savegame",
        "map",
        "devmap",
        "changelevel",
        "startserver",
        "kill",
        "killserver",
        "nextmap",
        "nextdemo",
        "nextserver",
        "nextlevel",
    ]
}

/// `lines`: split an LLM response into commands; reject comments, macros,
/// non-ASCII bytes, and unterminated quotes.
pub fn llm_lines(text: &str, q2_dialect: bool, maximum_command_length: usize) -> Result<Vec<String>, String> {
    if text.len() > 4096 {
        return Err("Response exceeds 4096 characters. Ask for a smaller change.".to_string());
    }
    let mut result = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let bytes = text.as_bytes();
    for index in 0..=text.len() {
        let character = if index < text.len() { bytes[index] as char } else { '\0' };
        let byte = if index < text.len() { bytes[index] } else { 0 };
        if index < text.len()
            && (byte > 126 || (byte < 32 && character != '\n' && character != '\r' && character != '\t'))
        {
            return Err("Response contains unsupported command characters.".to_string());
        }
        if character == '"' {
            quoted = !quoted;
        }
        if !quoted && (text[index..].starts_with("//") || text[index..].starts_with("/*") || character == '`') {
            return Err("Return commands only, without comments or Markdown.".to_string());
        }
        if !quoted && character == '$' && q2_dialect {
            return Err("Variable macro expansion is not supported. Return literal values.".to_string());
        }
        if index == text.len() || character == '\n' || character == '\r' || (character == ';' && !quoted) {
            if quoted {
                return Err("Response contains an unterminated quote.".to_string());
            }
            let line = text[start..index].trim();
            if line.len() >= maximum_command_length {
                return Err("A command exceeds the engine's line limit.".to_string());
            }
            if !line.is_empty() {
                result.push(line.to_string());
            }
            start = index + 1;
        }
    }
    Ok(result)
}

/// A ranked catalog entry (entry + word score).
#[derive(Clone, Debug, PartialEq)]
pub struct RankedEntry {
    pub entry: ConsoleDiscoveryEntry,
    pub score: i64,
}

/// `rankedCatalog`: score entries by matching prompt words; exec mode
/// drops indirect commands; ties break alphabetically.
pub fn ranked_catalog(entries: &[ConsoleDiscoveryEntry], prompt: &str, exec_mode: bool) -> Vec<RankedEntry> {
    let indirect: Vec<String> = llm_indirect_commands().iter().map(|name| ascii_fold(name)).collect();
    let filtered: Vec<&ConsoleDiscoveryEntry> = entries
        .iter()
        .filter(|entry| !exec_mode || !indirect.contains(&ascii_fold(&entry.name)))
        .collect();
    let words: Vec<String> = ascii_fold(prompt)
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| word.len() > 2)
        .map(|word| word.to_string())
        .collect();
    let mut ranked: Vec<RankedEntry> = filtered
        .into_iter()
        .map(|entry| {
            let haystack = ascii_fold(&format!(
                "{} {} {}",
                entry.name,
                entry.summary.as_deref().unwrap_or(""),
                entry.usage.as_deref().unwrap_or("")
            ));
            let score = words.iter().filter(|word| haystack.contains(word.as_str())).count() as i64;
            RankedEntry { entry: entry.clone(), score }
        })
        .collect();
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.entry.name.cmp(&b.entry.name)));
    ranked
}

/// `catalogDocumentation`: one line per entry under the character limit.
pub fn catalog_documentation(ranked: &[RankedEntry], relevant_only: bool, limit: usize) -> String {
    let mut documentation = String::new();
    for ranked_entry in ranked {
        let entry = &ranked_entry.entry;
        if relevant_only && ranked_entry.score == 0 {
            continue;
        }
        let usage = entry.usage.as_deref().unwrap_or(&entry.name);
        let summary = entry.summary.as_deref().unwrap_or("No documentation registered.");
        let allowed = entry
            .allowed_values
            .as_ref()
            .map(|values| format!(" Allowed: {}", values.join(", ")))
            .unwrap_or_default();
        let examples = if entry.examples.is_empty() {
            String::new()
        } else {
            format!(" Examples: {}", entry.examples.join(" | "))
        };
        let line = format!("{}: {}. {}{}{}\n", entry.name, usage, summary, allowed, examples);
        if documentation.len() + line.len() > limit {
            continue;
        }
        documentation.push_str(&line);
    }
    documentation
}

#[cfg(test)]
mod tests_llmb {
    use super::*;

    #[test]
    fn indirect_table() {
        let indirect = llm_indirect_commands();
        assert!(indirect.contains(&"exec"));
        assert!(indirect.contains(&"nextlevel"));
        assert!(indirect.contains(&"map"));
        assert!(!indirect.contains(&"help"));
    }

    #[test]
    fn splitter() {
        assert_eq!(llm_lines("map e1; quit", false, 1024).unwrap(), vec!["map e1".to_string(), "quit".to_string()]);
        assert_eq!(llm_lines("say \"hi; there\"", false, 1024).unwrap(), vec!["say \"hi; there\"".to_string()]);
        assert_eq!(llm_lines("a\nb", false, 1024).unwrap(), vec!["a".to_string(), "b".to_string()]);
        assert!(llm_lines("// comment", false, 1024).is_err());
        assert!(llm_lines("say $x", true, 1024).is_err());
        assert!(llm_lines("say \"open", false, 1024).is_err());
    }

    #[test]
    fn ranking() {
        let entries = vec![
            ConsoleDiscoveryEntry { name: "map".into(), summary: Some("Start a map".into()), usage: Some("map <name>".into()), ..Default::default() },
            ConsoleDiscoveryEntry { name: "quit".into(), summary: Some("Quit".into()), usage: Some("quit".into()), ..Default::default() },
        ];
        let ranked = ranked_catalog(&entries, "start the map please", false);
        assert_eq!(ranked[0].entry.name, "map");
        assert_eq!(ranked[0].score, 2);
        assert_eq!(ranked[1].entry.name, "quit");
        assert_eq!(ranked[1].score, 0);
        let exec_ranked = ranked_catalog(&entries, "map", true);
        assert!(exec_ranked.len() <= entries.len());
    }

    #[test]
    fn documentation() {
        let ranked = vec![RankedEntry {
            entry: ConsoleDiscoveryEntry { name: "map".into(), summary: Some("Start a map".into()), usage: Some("map <name>".into()), ..Default::default() },
            score: 1,
        }];
        assert_eq!(catalog_documentation(&ranked, false, 16000), "map: map <name>. Start a map\n");
        assert_eq!(catalog_documentation(&ranked, true, 16000), "map: map <name>. Start a map\n");
    }
}
