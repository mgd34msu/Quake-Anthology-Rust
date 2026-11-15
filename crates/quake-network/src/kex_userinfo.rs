// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX seat userinfo selection.
//! Port of `q2KexSeatUserinfo` from `src/network/q2/handshake.ts`.

fn set_pair(pairs: &mut Vec<(String, String)>, key: String, value: String) {
    if let Some(slot) = pairs.iter_mut().find(|entry| entry.0 == key) {
        slot.1 = value;
    } else {
        pairs.push((key, value));
    }
}

/// `q2KexSeatUserinfo`: folds `_N` suffixed pairs for `seat` over the
/// base pairs. Empty input stays empty; odd pair counts are rejected.
pub fn q2_kex_seat_userinfo(text: &str, seat: i64) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let parts: Vec<&str> = text.split('\\').collect();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut selected: Vec<(String, String)> = Vec::new();
    let mut index = if text.starts_with('\\') { 1 } else { 0 };
    while index < parts.len() {
        let key = parts.get(index).copied();
        let value = parts.get(index + 1).copied();
        let (Some(key), Some(value)) = (key, value) else {
            return Err("Invalid KEX userinfo pairs".to_string());
        };
        match seat_suffix(key) {
            None => set_pair(&mut pairs, key.to_string(), value.to_string()),
            Some((base, number)) => {
                if number == seat {
                    set_pair(&mut selected, base.to_string(), value.to_string());
                }
            }
        }
        index += 2;
    }
    for (key, value) in selected {
        set_pair(&mut pairs, key, value);
    }
    Ok(pairs
        .iter()
        .map(|(key, value)| format!("\\{key}\\{value}"))
        .collect::<Vec<_>>()
        .join(""))
}

fn seat_suffix(key: &str) -> Option<(&str, i64)> {
    let at = key.rfind('_')?;
    if at == 0 || at + 1 == key.len() {
        return None;
    }
    let digits = &key[at + 1..];
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok().map(|number| (&key[..at], number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_seat_pairs() {
        assert_eq!(q2_kex_seat_userinfo("", 1).unwrap(), "");
        assert_eq!(
            q2_kex_seat_userinfo("\\name\\bob\\score\\5", 1).unwrap(),
            "\\name\\bob\\score\\5"
        );
        assert_eq!(
            q2_kex_seat_userinfo("\\name\\bob\\score_1\\10\\score\\5", 1).unwrap(),
            "\\name\\bob\\score\\10"
        );
        assert_eq!(
            q2_kex_seat_userinfo("\\score_2\\10", 1).unwrap(),
            ""
        );
        assert_eq!(
            q2_kex_seat_userinfo("\\score_2\\10", 2).unwrap(),
            "\\score\\10"
        );
        assert!(q2_kex_seat_userinfo("\\a\\1\\b", 1).is_err());
    }
}
