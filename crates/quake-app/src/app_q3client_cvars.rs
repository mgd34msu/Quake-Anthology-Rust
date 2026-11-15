// NEEDS-LIB-REGISTRATION: pub mod app_q3client_cvars; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cvars live layer.
//! Port of `src/app/bootstrap/q3-client/cvars.ts` (`Q3ClientCvars`):
//! per-owner registry selection, Q3 vs non-Q3 registration rules,
//! `bindVm` handle table (1024 `MAX_CVARS`), `readVm` revision
//! tracking, and `infoString` projection over the existing
//! `quake-core` cvar kernels (`CvarRegistry`, `CvarFlag`,
//! `Q2CvarFlag`, `set_info_value`).

use quake_core::cvar_info::{set_info_value, InfoDialect, InfoOptions, InfoTarget};
use quake_core::cvars::CvarFlag;

/// Maximum VM cvar handles (`MAX_CVARS`).
pub const MAX_CVARS: usize = 1024;

/// Default info-string maximum length.
pub const INFO_STRING_MAXIMUM: usize = 1024;

/// Info flag bits considered for Q3 projection.
pub const INFO_FLAGS: u32 = (CvarFlag::UserInfo.as_u32())
    | (CvarFlag::ServerInfo.as_u32())
    | (CvarFlag::SystemInfo.as_u32());

/// `Q2CvarFlag::Private` discriminant.
pub const Q2_PRIVATE_FLAG: u32 = 64;

/// One bound VM handle entry.
#[derive(Clone, Debug)]
pub struct VmHandle {
    pub owner: String,
    pub name: String,
    pub revision: i64,
}

/// Owner selection: Q3 names route to the Q3 owner.
pub fn owner_for(name: &str, q3_owner: &str, guest_owner: &str) -> String {
    let is_q3 = name.starts_with("sv_")
        || name.starts_with("cl_")
        || name.starts_with("cm_")
        || name.starts_with("sv")
        || name.starts_with("cl");
    if is_q3 {
        q3_owner.to_string()
    } else {
        guest_owner.to_string()
    }
}

/// Registration rule: unknown guest cvars need a Q3 seat owner.
pub fn registration_allowed(existing: bool, q3_owner: bool) -> Result<(), String> {
    if !existing && !q3_owner {
        return Err("Unknown guest cvars require a Q3 seat owner".to_string());
    }
    Ok(())
}

/// Is a cvar info-flagged for the info string?
pub fn info_flagged(flags: u32, requested: u32, q3_dialect: bool, q2_private: bool) -> bool {
    let projected = if q3_dialect {
        flags
    } else {
        flags & (CvarFlag::UserInfo.as_u32() | CvarFlag::ServerInfo.as_u32())
    };
    if (projected & requested) == 0 {
        return false;
    }
    if q2_private && (flags & Q2_PRIVATE_FLAG) != 0 {
        return false;
    }
    true
}

/// Info-string target from requested flags.
pub fn info_target(requested: u32) -> InfoTarget {
    if (requested & CvarFlag::UserInfo.as_u32()) != 0 {
        InfoTarget::ClientUserinfo
    } else {
        InfoTarget::ServerInfo
    }
}

/// Append one key/value to an info string over the kernel.
pub fn append_info_value(
    input: &str,
    key: &str,
    value: &str,
    requested: u32,
    maximum_length: usize,
) -> Result<String, String> {
    let options = InfoOptions {
        dialect: InfoDialect::Q3,
        maximum_length,
        target: info_target(requested),
        server_high_characters: false,
        print: String::new(),
    };
    set_info_value(input, key, value, &options)
}

/// `bindVm` capacity probe: handles fill to `MAX_CVARS`.
pub fn handles_full(count: usize) -> bool {
    count >= MAX_CVARS
}

/// `readVm` revision bump on value/count change.
pub fn revision_bumped(
    previous: Option<(String, f32, i32, i64)>,
    current: &(String, f32, i32, i64),
    owner_changed: bool,
) -> bool {
    if owner_changed {
        return true;
    }
    match previous {
        None => true,
        Some(prev) => {
            prev.0 != current.0 || prev.1 != current.1 || prev.2 != current.2 || prev.3 != current.3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_routing() {
        assert_eq!(owner_for("sv_maxclients", "q3", "guest"), "q3");
        assert_eq!(owner_for("cl_run", "q3", "guest"), "q3");
        assert_eq!(owner_for("cm_noCurves", "q3", "guest"), "q3");
        assert_eq!(owner_for("scr_usekfont", "q3", "guest"), "guest");
    }

    #[test]
    fn registration_gate() {
        assert!(registration_allowed(true, false).is_ok());
        assert!(registration_allowed(false, true).is_ok());
        assert_eq!(
            registration_allowed(false, false).unwrap_err(),
            "Unknown guest cvars require a Q3 seat owner"
        );
    }

    #[test]
    fn info_flag_projection() {
        let user = CvarFlag::UserInfo.as_u32();
        let server = CvarFlag::ServerInfo.as_u32();
        assert!(info_flagged(user, user, true, false));
        assert!(info_flagged(user, user, false, false));
        assert!(!info_flagged(server, user, false, false));
        assert!(!info_flagged(user | Q2_PRIVATE_FLAG, user, false, true));
        assert_eq!(info_target(user), InfoTarget::ClientUserinfo);
        assert_eq!(info_target(server), InfoTarget::ServerInfo);
    }

    #[test]
    fn info_append_kernel() {
        let out = append_info_value(
            "",
            "name",
            "player",
            CvarFlag::UserInfo.as_u32(),
            INFO_STRING_MAXIMUM,
        )
        .unwrap();
        assert!(out.contains("name"));
        assert!(out.contains("player"));
    }

    #[test]
    fn handle_capacity_and_revision() {
        assert!(!handles_full(1023));
        assert!(handles_full(1024));
        let prev = ("10".to_string(), 10.0f32, 10i32, 3i64);
        let same = ("10".to_string(), 10.0f32, 10i32, 3i64);
        let changed = ("11".to_string(), 11.0f32, 11i32, 4i64);
        assert!(!revision_bumped(Some(prev.clone()), &same, false));
        assert!(revision_bumped(Some(prev), &changed, false));
        assert!(revision_bumped(None, &same, false));
    }
}
