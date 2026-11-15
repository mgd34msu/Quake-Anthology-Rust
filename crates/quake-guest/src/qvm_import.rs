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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_known_imports() {
        assert_eq!(decode_engine_import(QvmRole::Qagame, 0, AbiProfile::Q3Modern), Some(0));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 45, AbiProfile::Q3Modern), Some(45));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 46, AbiProfile::Q3Modern), None);
        assert_eq!(decode_engine_import(QvmRole::Qagame, 200, AbiProfile::Q3Modern), Some(200));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 211, AbiProfile::Q3Modern), Some(211));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 212, AbiProfile::Q3Modern), None);
        assert_eq!(decode_engine_import(QvmRole::Qagame, 500, AbiProfile::Q3Modern), Some(500));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 581, AbiProfile::Q3Modern), Some(581));
        assert_eq!(decode_engine_import(QvmRole::Qagame, 582, AbiProfile::Q3Modern), None);
        assert_eq!(decode_engine_import(QvmRole::Qagame, -1, AbiProfile::Q3Modern), None);
    }

    #[test]
    fn cgame_range() {
        assert_eq!(decode_engine_import(QvmRole::Cgame, 0, AbiProfile::Q3Modern), Some(0));
        assert_eq!(decode_engine_import(QvmRole::Cgame, 89, AbiProfile::Q3Modern), Some(89));
        assert_eq!(decode_engine_import(QvmRole::Cgame, 90, AbiProfile::Q3Modern), None);
        assert_eq!(decode_engine_import(QvmRole::Cgame, 100, AbiProfile::Q3Modern), Some(100));
        assert_eq!(decode_engine_import(QvmRole::Cgame, 108, AbiProfile::Q3Modern), Some(108));
        assert_eq!(decode_engine_import(QvmRole::Cgame, 112, AbiProfile::Q3Modern), None);
    }

    #[test]
    fn modern_ui_admits_ranges() {
        assert_eq!(decode_engine_import(QvmRole::Ui, 87, AbiProfile::Q3Modern), Some(87));
        assert_eq!(decode_engine_import(QvmRole::Ui, 88, AbiProfile::Q3Modern), None);
        assert_eq!(decode_engine_import(QvmRole::Ui, 100, AbiProfile::Q3Modern), Some(100));
        assert_eq!(decode_engine_import(QvmRole::Ui, 108, AbiProfile::Q3Modern), Some(108));
        assert_eq!(decode_engine_import(QvmRole::Ui, 109, AbiProfile::Q3Modern), None);
    }

    #[test]
    fn legacy_ui_remap() {
        assert_eq!(legacy_ui_adjust(45), Some(45));
        assert_eq!(legacy_ui_adjust(88), Some(88));
        assert_eq!(legacy_ui_adjust(46), None);
        assert_eq!(legacy_ui_adjust(49), None);
        assert_eq!(legacy_ui_adjust(50), Some(46));
        assert_eq!(legacy_ui_adjust(58), Some(54));
        // 50 shifts to 46, which is inside the admitted 0..=87 set.
        assert_eq!(decode_engine_import(QvmRole::Ui, 50, AbiProfile::Legacy), Some(46));
        assert_eq!(decode_engine_import(QvmRole::Ui, 59, AbiProfile::Legacy), Some(59));
    }
}
