// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM import classification.
//! Port of `src/compat/qvm/syscalls.ts` (`classify`) and the
//! `src/compat/qvm/abi.ts` enum decoders: admits exactly the numeric
//! members of each import enum; unadmitted traps are extensions.

/// QVM role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmRole {
    Qagame,
    Cgame,
    Ui,
}

/// ABI profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiProfile {
    Q3Modern,
    Legacy,
}

/// Admitted trap sets (numeric enum members).
fn admitted_qagame(word: i32) -> bool {
    (0..=45).contains(&word)
        || (200..=211).contains(&word)
        || (300..=318).contains(&word)
        || (400..=423).contains(&word)
        || (500..=581).contains(&word)
}

fn admitted_cgame(word: i32) -> bool {
    (0..=89).contains(&word) || (100..=111).contains(&word)
}

fn admitted_ui(word: i32) -> bool {
    (0..=87).contains(&word) || (100..=108).contains(&word)
}

/// Decode a raw trap word into an engine import, if admitted.
pub fn decode_engine_import(role: QvmRole, word: i32, profile: AbiProfile) -> Option<i32> {
    match role {
        QvmRole::Qagame => admitted_qagame(word).then_some(word),
        QvmRole::Cgame => admitted_cgame(word).then_some(word),
        QvmRole::Ui => {
            if profile == AbiProfile::Q3Modern {
                admitted_ui(word).then_some(word)
            } else if (46..=49).contains(&word) {
                None
            } else if (50..=58).contains(&word) {
                let adjusted = word - 4;
                admitted_ui(adjusted).then_some(adjusted)
            } else {
                admitted_ui(word).then_some(word)
            }
        }
    }
}

/// Legacy UI adjustment: traps 50..=58 shift down by four, 46..=49 drop.
pub fn legacy_ui_adjust(word: i32) -> Option<i32> {
    if (46..=49).contains(&word) {
        return None;
    }
    if (50..=58).contains(&word) {
        return Some(word - 4);
    }
    Some(word)
}
