// SPDX-License-Identifier: GPL-2.0-or-later
//! Physical inputs retain SDL button IDs in events and saved seat settings.
//! Port of `src/input/mouse-buttons.ts`.

#[path = "bind_goldens.rs"]
mod bind_goldens;

/// The swap is its own inverse.
pub fn quake_mouse_button(physical_button: i64) -> i64 {
    match physical_button {
        2 => 3,
        3 => 2,
        other => other,
    }
}

pub fn physical_mouse_button(quake_button: i64) -> i64 {
    quake_mouse_button(quake_button)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &bind_goldens::BindCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        for (key, button) in [
            ("quake-0", 0),
            ("quake-1", 1),
            ("quake-2", 2),
            ("quake-3", 3),
            ("quake-4", 4),
            ("quake-neg", -1),
        ] {
            obs.push((key.to_string(), quake_mouse_button(button).to_string()));
        }
        for (key, button) in [
            ("physical-0", 0),
            ("physical-2", 2),
            ("physical-3", 3),
            ("physical-4", 4),
        ] {
            obs.push((key.to_string(), physical_mouse_button(button).to_string()));
        }
        obs
    }

    #[test]
    fn mouse_buttons_goldens() {
        for &case in bind_goldens::BIND_CASES {
            if case.name != "mouse-buttons" {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "mouse-buttons case {}", case.name);
        }
    }
}
