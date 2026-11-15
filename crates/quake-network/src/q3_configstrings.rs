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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_send_commands() {
        assert_eq!(q3_configstring_commands(1, "hello"), vec!["cs 1 \"hello\""]);
        assert_eq!(q3_configstring_commands(0, ""), vec!["cs 0 \"\""]);
        let exact = "a".repeat(999);
        assert_eq!(q3_configstring_commands(2, &exact), vec![format!("cs 2 \"{exact}\"")]);
        let long = "b".repeat(1000);
        let commands = q3_configstring_commands(3, &long);
        assert_eq!(commands.len(), 2);
        assert!(commands[0].starts_with("bcs0 3 \""));
        assert!(commands[1].starts_with("bcs2 3 \""));
        let longer = "c".repeat(2500);
        let commands = q3_configstring_commands(4, &longer);
        assert_eq!(commands.len(), 3);
        assert!(commands[1].starts_with("bcs1 4 \""));
    }
}
