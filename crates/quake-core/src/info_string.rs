// SPDX-License-Identifier: GPL-2.0-or-later
//! Info_ValueForKey/Info_SetValueForKey from q_shared.c.
//! Port of `src/core/info-string.ts`.

use crate::command_text::ascii_fold;

pub fn print_info(text: &str, print: &mut dyn FnMut(String)) {
    let mut cursor = if text.starts_with('\\') { 1 } else { 0 };
    while cursor < text.len() {
        let separator = text[cursor..].find('\\').map(|i| cursor + i);
        let key_end = separator.unwrap_or(text.len());
        let key = &text[cursor..key_end];
        assert!(
            key.len() < 512,
            "Info_Print would overflow its source key buffer"
        );
        let mut padded = key.to_string();
        while padded.len() < 20 {
            padded.push(' ');
        }
        // TS padEnd(20) pads with spaces to at least 20.
        print(padded);
        let Some(sep) = separator else {
            print("MISSING VALUE\n".to_string());
            return;
        };
        let next = text[sep + 1..].find('\\').map(|i| sep + 1 + i);
        let value_end = next.unwrap_or(text.len());
        let value = &text[sep + 1..value_end];
        assert!(
            value.len() < 512,
            "Info_Print would overflow its source value buffer"
        );
        print(format!("{}\n", value));
        cursor = match next {
            Some(n) => n + 1,
            None => text.len(),
        };
    }
}

/// C byte strings end at NUL; returns the first case-insensitive key.
pub fn info_value_for_key(input: &str, wanted: &str, maximum_length: usize) -> String {
    assert!(
        (1..=8192).contains(&maximum_length),
        "Invalid source info-string bound"
    );
    let end = input.find('\0').unwrap_or(input.len());
    let text = &input[..end];
    let key_end = wanted.find('\0').unwrap_or(wanted.len());
    let key = &wanted[..key_end];
    assert!(
        text.len() < maximum_length,
        "Info_ValueForKey: oversize infostring"
    );
    for value in [text, key] {
        for (i, c) in value.chars().enumerate() {
            assert!(
                (c as u32) <= 255,
                "Info_ValueForKey requires byte characters at {}",
                i
            );
        }
    }
    let folded_key = ascii_fold(key);
    let mut cursor = if text.starts_with('\\') { 1 } else { 0 };
    while cursor < text.len() {
        let Some(separator) = text[cursor..].find('\\').map(|i| cursor + i) else {
            return String::new();
        };
        let next = text[separator + 1..].find('\\').map(|i| separator + 1 + i);
        let value_end = next.unwrap_or(text.len());
        if ascii_fold(&text[cursor..separator]) == folded_key {
            return text[separator + 1..value_end].to_string();
        }
        cursor = value_end + 1;
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_case_insensitively() {
        assert_eq!(
            info_value_for_key("\\name\\Foo\\color\\5", "NAME", 8192),
            "Foo"
        );
        assert_eq!(info_value_for_key("\\name\\Foo", "missing", 8192), "");
    }
}
