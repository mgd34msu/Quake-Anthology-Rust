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
pub fn llm_lines(
    text: &str,
    q2_dialect: bool,
    maximum_command_length: usize,
) -> Result<Vec<String>, String> {
    if text.len() > 4096 {
        return Err("Response exceeds 4096 characters. Ask for a smaller change.".to_string());
    }
    let mut result = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let bytes = text.as_bytes();
    for index in 0..=text.len() {
        let character = if index < text.len() {
            bytes[index] as char
        } else {
            '\0'
        };
        let byte = if index < text.len() { bytes[index] } else { 0 };
        if index < text.len()
            && (byte > 126
                || (byte < 32 && character != '\n' && character != '\r' && character != '\t'))
        {
            return Err("Response contains unsupported command characters.".to_string());
        }
        if character == '"' {
            quoted = !quoted;
        }
        if !quoted
            && (text[index..].starts_with("//")
                || text[index..].starts_with("/*")
                || character == '`')
        {
            return Err("Return commands only, without comments or Markdown.".to_string());
        }
        if !quoted && character == '$' && q2_dialect {
            return Err(
                "Variable macro expansion is not supported. Return literal values.".to_string(),
            );
        }
        if index == text.len()
            || character == '\n'
            || character == '\r'
            || (character == ';' && !quoted)
        {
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
pub fn ranked_catalog(
    entries: &[ConsoleDiscoveryEntry],
    prompt: &str,
    exec_mode: bool,
) -> Vec<RankedEntry> {
    let indirect: Vec<String> = llm_indirect_commands()
        .iter()
        .map(|name| ascii_fold(name))
        .collect();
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
            let score = words
                .iter()
                .filter(|word| haystack.contains(word.as_str()))
                .count() as i64;
            RankedEntry {
                entry: entry.clone(),
                score,
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.entry.name.cmp(&b.entry.name))
    });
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
        let summary = entry
            .summary
            .as_deref()
            .unwrap_or("No documentation registered.");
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
        let line = format!(
            "{}: {}. {}{}{}\n",
            entry.name, usage, summary, allowed, examples
        );
        if documentation.len() + line.len() > limit {
            continue;
        }
        documentation.push_str(&line);
    }
    documentation
}
