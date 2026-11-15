// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy UI runtime shell.
//! Port of `src/ui/common/legacy/runtime.ts` (event/resource subset).

/// `UiKeyEvent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiKeyEvent {
    Key { code: u32, down: bool },
    Character { code: u32 },
}

/// Audio gate: local sounds require a name or handle.
pub fn audio_valid(sound: Option<&str>) -> bool {
    sound.is_some_and(|name| !name.is_empty())
}

/// Cinematic asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCinematicAsset {
    pub path: String,
}

/// Cinematic instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCinematicInstance {
    pub asset: UiCinematicAsset,
    pub handle: usize,
}

/// Resource registration gate.
pub fn resource_path_valid(path: Option<&str>) -> bool {
    path.is_none_or(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_and_gates() {
        assert_eq!(UiKeyEvent::Key { code: 65, down: true }, UiKeyEvent::Key { code: 65, down: true });
        assert_ne!(UiKeyEvent::Key { code: 65, down: true }, UiKeyEvent::Character { code: 65 });
        assert!(audio_valid(Some("sound.wav")));
        assert!(!audio_valid(None));
        assert!(resource_path_valid(None));
        assert!(resource_path_valid(Some("font.ttf")));
        assert!(!resource_path_valid(Some("")));
        let asset = UiCinematicAsset { path: "movie.bik".to_string() };
        let instance = UiCinematicInstance { asset, handle: 0 };
        assert_eq!(instance.handle, 0);
    }
}
