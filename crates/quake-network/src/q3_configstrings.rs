// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 configstring send commands.
//! Port of `q3ConfigstringCommands` from `src/network/q3/configstrings.ts`.

/// Chunk a configstring value into sendable `cs`/`bcs0`/`bcs1`/`bcs2`
/// commands (999-character chunks).
pub fn q3_configstring_commands(index: i64, value: &str) -> Vec<String> {
    let chunks: Vec<String> = if value.is_empty() {
        vec![String::new()]
    } else {
        let chars: Vec<char> = value.chars().collect();
        chars
            .chunks(999)
            .map(|chunk| chunk.iter().collect::<String>())
            .collect()
    };
    let count = chunks.len();
    chunks
        .into_iter()
        .enumerate()
        .map(|(part, chunk)| {
            let verb = if count == 1 {
                "cs"
            } else if part == 0 {
                "bcs0"
            } else if part == count - 1 {
                "bcs2"
            } else {
                "bcs1"
            };
            format!("{verb} {index} \"{chunk}\"")
        })
        .collect()
}
