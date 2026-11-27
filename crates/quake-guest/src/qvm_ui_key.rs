// SPDX-License-Identifier: GPL-2.0-or-later
//! UI CD-key trap dispatch.
//! Port of the UI CD-key routing in
//! `src/compat/qvm/ui-key-syscalls.ts` (`qvmUiKeySyscall`);
//! storage reads/writes stay host-bound.

use quake_core::q3_cd_key::validate_q3_cd_key;

/// `UI_GET_CDKEY` trap number (UI import ordinal).
pub const UI_GET_CDKEY: i32 = 53;

/// `UI_SET_CDKEY` trap number.
pub const UI_SET_CDKEY: i32 = 54;

/// `UI_VERIFY_CDKEY` trap number.
pub const UI_VERIFY_CDKEY: i32 = 81;

/// CD-key store surface.
pub trait CdKeyStore {
    fn read_ui(&self, unique_key_result: i64, game_directory: &str) -> [u8; 17];
    fn write_ui(&self, unique_key_result: i64, game_directory: &str, source: &[u8; 16]);
    fn game_directory(&self) -> String;
}

/// CD-key call outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum UiKeyOutcome {
    Unhandled,
    Read([u8; 17]),
    Written,
    Verified(bool),
}

/// `qvmUiKeySyscall` routing (non-async core).
pub fn dispatch_ui_key(
    trap: i32,
    key_pointer_text: &str,
    checksum_text: Option<&str>,
    services: &dyn CdKeyStore,
    unique_key_result: i64,
) -> UiKeyOutcome {
    match trap {
        UI_GET_CDKEY => {
            let directory = services.game_directory();
            UiKeyOutcome::Read(services.read_ui(unique_key_result, &directory))
        }
        UI_SET_CDKEY => {
            if key_pointer_text.len() < 16 {
                return UiKeyOutcome::Unhandled;
            }
            let mut source = [0u8; 16];
            source.copy_from_slice(&key_pointer_text.as_bytes()[..16]);
            services.write_ui(unique_key_result, &services.game_directory(), &source);
            UiKeyOutcome::Written
        }
        UI_VERIFY_CDKEY => {
            if key_pointer_text.len() != 16 {
                return UiKeyOutcome::Verified(false);
            }
            UiKeyOutcome::Verified(validate_q3_cd_key(key_pointer_text, checksum_text))
        }
        _ => UiKeyOutcome::Unhandled,
    }
}
