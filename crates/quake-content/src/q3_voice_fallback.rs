// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 voice fallback resolution.
//! Port of `src/app/bootstrap/audio/q3.ts` (`q3VoiceFallback`).
//! The character/client-code edition follows the selected provider,
//! including inherited mods.

/// Product expectation in the inheritance chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductExpectation {
    Missionpack,
    Base,
    BaseProduct(usize),
}

/// `q3VoiceFallback`: walk the product chain to the edition that owns
/// character/client code and resolve its custom-sound fallback.
pub fn q3_voice_fallback(
    start: usize,
    product: &mut dyn FnMut(usize) -> ProductExpectation,
    team_game: bool,
) -> &'static str {
    let mut current = start;
    loop {
        match product(current) {
            ProductExpectation::Missionpack => {
                return crate::q3_presentation_media::custom_sound_fallback(true, team_game)
            }
            ProductExpectation::Base => {
                return crate::q3_presentation_media::custom_sound_fallback(false, team_game)
            }
            ProductExpectation::BaseProduct(next) => current = next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missionpack_team_game_uses_james() {
        let mut product = |_| ProductExpectation::Missionpack;
        assert_eq!(q3_voice_fallback(0, &mut product, true), "james");
    }

    #[test]
    fn missionpack_solo_uses_sarge() {
        let mut product = |_| ProductExpectation::Missionpack;
        assert_eq!(q3_voice_fallback(0, &mut product, false), "sarge");
    }

    #[test]
    fn base_always_uses_sarge() {
        let mut product = |_| ProductExpectation::Base;
        assert_eq!(q3_voice_fallback(0, &mut product, true), "sarge");
    }

    #[test]
    fn walks_inheritance_chain() {
        let mut product = |index| match index {
            0 => ProductExpectation::BaseProduct(1),
            1 => ProductExpectation::BaseProduct(2),
            _ => ProductExpectation::Missionpack,
        };
        assert_eq!(q3_voice_fallback(0, &mut product, true), "james");
    }
}
