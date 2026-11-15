// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease text fitting.
//! Pure core of `fitRereleaseText` from `src/compat/q2/rerelease/module.ts`:
//! NUL truncation, then a binary search for the longest prefix whose
//! UTF-8 byte length stays under capacity.

/// `fitRereleaseText`: NUL truncation plus the longest prefix whose
/// UTF-8 byte length stays under `capacity`. The search walks scalar
/// boundaries, which matches the JS character-slice result wherever a
/// multi-unit character straddles the boundary.
pub fn fit_rerelease_text(text: &str, capacity: usize) -> String {
    let terminated = match text.find('\0') {
        Some(end) => &text[..end],
        None => text,
    };
    if terminated.len() < capacity {
        return terminated.to_string();
    }
    // binary search over scalar boundaries for the longest fitting prefix
    let mut boundaries: Vec<usize> = terminated.char_indices().map(|(index, _)| index).collect();
    boundaries.push(terminated.len());
    let mut low = 0usize;
    let mut high = boundaries.len() - 1;
    while low < high {
        let middle = (low + high + 1) / 2;
        let cut = boundaries[middle];
        if terminated[..cut].len() < capacity {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    terminated[..boundaries[low]].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_passes_through() {
        assert_eq!(fit_rerelease_text("hello", 16), "hello");
        assert_eq!(fit_rerelease_text("", 0), "");
    }

    #[test]
    fn nul_truncates_first() {
        assert_eq!(fit_rerelease_text("ab\0cd", 16), "ab");
        assert_eq!(fit_rerelease_text("ab\0", 2), "a");
    }

    #[test]
    fn binary_search_finds_capacity_boundary() {
        // byte length < 4: "abc" is 3 bytes, "abcd" is exactly 4
        assert_eq!(fit_rerelease_text("abcd", 4), "abc");
        assert_eq!(fit_rerelease_text("abcd", 5), "abcd");
        // multibyte: each "é" is 2 UTF-8 bytes
        assert_eq!(fit_rerelease_text("ééé", 5), "éé");
        assert_eq!(fit_rerelease_text("ééé", 7), "ééé");
    }
}
