// SPDX-License-Identifier: GPL-2.0-or-later
//! Console kernels. Pure core of
//! `src/console/field.ts`, `metrics.ts`, `source-field.ts`.

/// Field maximum length.
pub const FIELD_MAX: usize = 1023;
/// Field width in chars.
pub const FIELD_WIDTH: usize = 78;
/// History capacity.
pub const HISTORY_CAPACITY: usize = 32;

/// ASCII fold (A-Z -> lowercase).
pub fn fold(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}
/// Completion matches: case-insensitive prefix, deduped in order.
pub fn completion_matches(prefix: &str, names: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let folded = fold(prefix);
    for name in names {
        if fold(name).starts_with(&folded) && !out.iter().any(|item| item == name) {
            out.push((*name).to_string());
        }
    }
    out
}
/// Common prefix (case-insensitive length walk).
pub fn common_prefix(matches: &[String]) -> String {
    let first = matches.first().cloned().unwrap_or_default();
    let mut length = first.len();
    for name in &matches[1..] {
        let mut grown = 0;
        while grown < length && fold(&first[grown..grown + 1]) == fold(&name[grown..grown + 1]) {
            grown += 1;
        }
        length = grown;
    }
    first[..length].to_string()
}
/// Complete token: (marker, prefix, tail).
pub fn split_token(text: &str) -> (String, String, String) {
    let marker = text.starts_with(['/', '\\']);
    let (marker, rest) = if marker {
        (text[..1].to_string(), &text[1..])
    } else {
        (String::new(), text)
    };
    match rest.find(char::is_whitespace) {
        Some(space) => (marker, rest[..space].to_string(), rest[space..].to_string()),
        None => (marker, rest.to_string(), String::new()),
    }
}
/// Cycle next index.
pub fn cycle_index(current: i32, reverse: bool, count: i32) -> usize {
    ((current + if reverse { -1 } else { 1 } + count) % count) as usize
}
/// sanitize field text: strip controls, truncate.
pub fn sanitize(text: &str, maximum: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(maximum)
        .collect()
}
/// Console metrics scale: explicit clamped 1..4, else automatic.
pub fn metrics_scale(explicit: Option<i32>, height_ratio: usize) -> i32 {
    match explicit {
        Some(value) if value > 0 => value.clamp(1, 4),
        _ => (height_ratio / 300).max(2) as i32,
    }
}
/// Automatic baseline: floor(height/ratio/300), min 2.
pub fn automatic_scale(height: usize, ratio: usize) -> usize {
    (height / ratio / 300).max(2)
}
/// Fit: explicit min(width/40, height/16), else min(width/256, height/96), min 1.
pub fn metrics_fit(explicit: bool, width: usize, height: usize) -> usize {
    if explicit {
        (width / 40).min(height / 16).max(1)
    } else {
        (width / 256).min(height / 96).max(1)
    }
}
/// Final scale: min(fit, round(requested*ratio)), min 1.
pub fn final_scale(fit: i32, requested: i32, ratio: usize) -> i32 {
    fit.min(requested * ratio as i32).max(1)
}
/// Line height: 8*scale.
pub fn line_height(scale: i32) -> i32 {
    8 * scale
}
/// Columns: floor((width - 16*scale)/cell), min 1.
pub fn columns(width: i32, scale: i32, cell: i32) -> i32 {
    ((width - 16 * scale) / cell).max(1)
}
/// Cell normalization: 6/cap height or 1.
pub fn cell_normalization(cap_height: Option<f64>) -> f64 {
    match cap_height {
        Some(height) => 6.0 / height,
        None => 1.0,
    }
}

#[cfg(test)]
mod console_kernels_tests {
    use super::*;

    #[test]
    fn completion() {
        let matches = completion_matches("Sa", &["save", "search", "quit"]);
        assert_eq!(matches, vec!["save"]);
        assert_eq!(common_prefix(&matches), "save");
        assert_eq!(
            common_prefix(&["save".to_string(), "save2".to_string()]),
            "save"
        );
        let (marker, prefix, tail) = split_token("/sav foo");
        assert_eq!(marker, "/");
        assert_eq!(prefix, "sav");
        assert_eq!(tail, " foo");
        assert_eq!(cycle_index(-1, false, 3), 0);
        assert_eq!(cycle_index(0, true, 3), 2);
    }

    #[test]
    fn fields() {
        assert_eq!(FIELD_MAX, 1023);
        assert_eq!(FIELD_WIDTH, 78);
        assert_eq!(HISTORY_CAPACITY, 32);
        assert_eq!(sanitize("a\x01b", 5), "ab");
        assert_eq!(sanitize("abcdef", 3), "abc");
        assert_eq!(fold("AbC"), "abc");
    }

    #[test]
    fn metrics() {
        assert_eq!(metrics_scale(Some(9), 60000), 4);
        assert_eq!(metrics_scale(Some(3), 60000), 3);
        assert_eq!(metrics_scale(None, 60000), 200);
        assert_eq!(automatic_scale(900, 1), 3);
        assert_eq!(metrics_fit(true, 800, 600), 20);
        assert_eq!(metrics_fit(false, 800, 600), 3);
        assert_eq!(final_scale(10, 3, 2), 6);
        assert_eq!(line_height(2), 16);
        assert_eq!(columns(832, 2, 8), 100);
        assert_eq!(cell_normalization(Some(6.0)), 1.0);
        assert_eq!(cell_normalization(None), 1.0);
    }
}
