// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 world text.
//! Port of `src/content/q2/rerelease/world-text.ts`
//! (`q2WorldText`): byte truncation and cell sizing.

/// Q2 world text input.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldTextInput {
    pub origin: [f64; 3],
    pub angles: Option<[f64; 3]>,
    pub text: String,
    pub color: [f64; 4],
    pub size: f64,
    pub depth_test: bool,
}

/// Q2 world text output.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldText {
    pub text: String,
    pub origin: [f64; 3],
    pub color: [f64; 4],
    pub cell_size: f64,
    pub distance_cull_factor: f64,
    pub billboard: bool,
    pub angles: Option<[f64; 3]>,
    pub depth_test: bool,
    pub font: String,
}

/// `q2WorldText` in `src/content/q2/rerelease/world-text.ts`.
/// Q2's textured debug font uses 127 byte glyphs and eight-unit
/// cells.
pub fn q2_world_text(input: &Q2WorldTextInput) -> Q2WorldText {
    let text: String = input
        .text
        .chars()
        .take(127)
        .map(|ch| (ch as u8) as char)
        .collect();
    Q2WorldText {
        text,
        origin: input.origin,
        color: input.color,
        cell_size: input.size * 8.0,
        distance_cull_factor: 0.004,
        billboard: input.angles.is_none(),
        angles: input.angles,
        depth_test: input.depth_test,
        font: "classic".to_string(),
    }
}
