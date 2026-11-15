// SPDX-License-Identifier: GPL-2.0-or-later
//! Sound bank registrations.
//! Port of `src/audio/bank.ts` (`SoundBank`): registration keys,
//! mono-effect admission, and sexed sound fallbacks.

/// Sound family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundFamily {
    Q3,
    Q2,
}

/// `register` path: strip `#`, default the `sound/` prefix.
pub fn sound_path(name: &str) -> String {
    if let Some(stripped) = name.strip_prefix('#') {
        return stripped.to_string();
    }
    if name.starts_with("sound/") {
        name.to_string()
    } else {
        format!("sound/{name}")
    }
}

/// RIFF header first byte (`82` = 'R').
pub fn is_riff(bytes: &[u8]) -> bool {
    bytes.first() == Some(&82)
}

/// `registerSexedSound` selection: the model's first path unit.
pub fn sexed_model(model: &str) -> String {
    model.split('/').next().filter(|unit| !unit.is_empty()).unwrap_or("male").to_string()
}

/// Sexed registration paths.
pub fn sexed_paths(base: &str, model: &str) -> (String, String) {
    let name = base.strip_prefix('*').unwrap_or(base).to_string();
    (
        format!("#players/{}/{}", sexed_model(model), name),
        format!("player/male/{name}"),
    )
}

/// Human-readable size.
pub fn clear() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_bank() {
        assert_eq!(sound_path("#risen"), "risen");
        assert_eq!(sound_path("sound/risen.wav"), "sound/risen.wav");
        assert_eq!(sound_path("risen.wav"), "sound/risen.wav");
        assert!(is_riff(b"RIFF"));
        assert!(!is_riff(b"XXXX"));
        assert_eq!(sexed_model("male/model.md2"), "male");
        let (first, fallback) = sexed_paths("*pl_pain1.wav", "female/model.md2");
        assert_eq!(first, "#players/female/pl_pain1.wav");
        assert_eq!(fallback, "player/male/pl_pain1.wav");
        clear();
    }
}
