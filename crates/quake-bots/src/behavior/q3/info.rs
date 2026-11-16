// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 userinfo set-value entry point. Port of `bots/behavior/q3/info.ts`,
//! a thin wrapper that delegates to `setInfoValue` (q3 dialect, 1024
//! length cap, server high characters). The semantics live in
//! [`crate::behavior::q3::catalog::info_set_value_for_key`].

/// `infoSetValueForKey(input, key, value, print)`: updates one key in a
/// backslash-delimited userinfo string and returns the new string, pushing
/// source-format diagnostic lines to `print` on rejected keys/values.
pub fn info_set_value_for_key(
    input: &str,
    key: &str,
    value: &str,
    print: &mut Vec<String>,
) -> String {
    crate::behavior::q3::catalog::info_set_value_for_key(input, key, value, print)
}
