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
        let middle = (low + high).div_ceil(2);
        let cut = boundaries[middle];
        if terminated[..cut].len() < capacity {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    terminated[..boundaries[low]].to_string()
}
