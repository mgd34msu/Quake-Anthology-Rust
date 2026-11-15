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

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| part.to_string()).collect()
    }

    #[test]
    fn modern_profile_passes_through() {
        assert_eq!(
            legacy_client_command(&argv(&["cs", "12", "x"]), QvmAbiProfile::Q3Modern),
            Some(argv(&["cs", "12", "x"]))
        );
    }

    #[test]
    fn non_cs_commands_pass_through() {
        assert_eq!(
            legacy_client_command(&argv(&["xyz", "12"]), QvmAbiProfile::Q3Legacy),
            Some(argv(&["xyz", "12"]))
        );
    }

    #[test]
    fn remaps_indices_20_to_23() {
        assert_eq!(
            legacy_client_command(&argv(&["cs", "20", "a"]), QvmAbiProfile::Q3Legacy),
            Some(argv(&["cs", "12", "a"]))
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "23"]), QvmAbiProfile::Q3Legacy),
            Some(argv(&["cs", "15"]))
        );
    }

    #[test]
    fn drops_indices_12_to_26_outside_remap() {
        assert_eq!(
            legacy_client_command(&argv(&["cs", "12"]), QvmAbiProfile::Q3Legacy),
            None
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "19"]), QvmAbiProfile::Q3Legacy),
            None
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "24"]), QvmAbiProfile::Q3Legacy),
            None
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "26"]), QvmAbiProfile::Q3Legacy),
            None
        );
    }

    #[test]
    fn passes_other_indices_and_bad_numbers() {
        assert_eq!(
            legacy_client_command(&argv(&["cs", "11"]), QvmAbiProfile::Q3Legacy),
            Some(argv(&["cs", "11"]))
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "27"]), QvmAbiProfile::Q3Legacy),
            Some(argv(&["cs", "27"]))
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs", "abc"]), QvmAbiProfile::Q3Legacy),
            None
        );
        assert_eq!(
            legacy_client_command(&argv(&["cs"]), QvmAbiProfile::Q3Legacy),
            None
        );
    }
}
