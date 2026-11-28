// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy client ABI command mapping.
//! Port of `src/compat/qvm/legacy-client-abi.ts` (`legacyClientCommand`).

/// QVM ABI profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmAbiProfile {
    Q3Modern,
    Q3Legacy,
}

/// Map a reliable source command into the client ABI.
///
/// Configstring commands carry canonical indices; `None` means the
/// command has no legacy mapping and is dropped.
pub fn legacy_client_command(argv: &[String], profile: QvmAbiProfile) -> Option<Vec<String>> {
    if profile == QvmAbiProfile::Q3Modern || argv.first().map(String::as_str) != Some("cs") {
        return Some(argv.to_vec());
    }
    let index: i32 = argv.get(1).and_then(|text| text.parse().ok())?;
    if (20..=23).contains(&index) {
        let mut result = vec!["cs".to_string(), (index - 8).to_string()];
        result.extend_from_slice(&argv[2..]);
        return Some(result);
    }
    if (12..=26).contains(&index) {
        return None;
    }
    Some(argv.to_vec())
}
