// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client presentation contracts.
//! Port of `src/contracts/mod-client-presentation.ts`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcModClientPresentation {
    None,
    ReplaceVitals,
    SetView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModClientPresentation {
    None,
    LayoutOverlay,
    ReplaceStatus,
    Playerstate,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_variants() {
        assert_eq!(QcModClientPresentation::None as u8, 0);
        assert_ne!(NativeModClientPresentation::Playerstate as u8, 0);
    }
}
