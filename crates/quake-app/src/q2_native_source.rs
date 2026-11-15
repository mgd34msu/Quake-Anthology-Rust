// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native guest shell.
//! Port of `src/app/bootstrap/simulation/q2-native-world.ts`
//! (`Q2NativeWorld`, `prepareQ2Guest`, `nativeModuleIdentity` subset).

/// Prepared native guest.
#[derive(Clone, Debug)]
pub struct PreparedQ2NativeGuest {
    pub module: String,
    pub edition: String,
}

/// Native module identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleIdentity {
    pub module: String,
    pub edition: String,
}

/// `prepareQ2Guest` edition selection: the PE header ABI decides the
/// edition (x86-64 rerelease vs i386 classic).
pub fn q2_guest_edition_for_abi(abi_kind: &str) -> &'static str {
    if abi_kind == "windows-x86-64" {
        "rerelease"
    } else {
        "classic"
    }
}

/// `prepareQ2Guest` API correction for the selected edition.
pub fn q2_guest_api_for_edition(edition: &str) -> Result<(&'static str, i32), String> {
    match edition {
        "rerelease" => Ok(("q2-rerelease-game", 2023)),
        "classic" => Ok(("q2-classic-game", 3)),
        _ => Err(format!("Invalid Q2 native edition: {edition}")),
    }
}

/// Prepare a native guest; empty module fails closed.
pub fn prepare_q2_guest(module: String, edition: String) -> Result<PreparedQ2NativeGuest, String> {
    if module.is_empty() {
        return Err("Native Q2 module is required".to_string());
    }
    if edition != "classic" && edition != "rerelease" {
        return Err(format!("Invalid Q2 native edition: {edition}"));
    }
    Ok(PreparedQ2NativeGuest { module, edition })
}

/// `nativeModuleIdentity`.
pub fn native_module_identity(prepared: &PreparedQ2NativeGuest) -> ModuleIdentity {
    ModuleIdentity {
        module: prepared.module.clone(),
        edition: prepared.edition.clone(),
    }
}

/// Native world tick; fails closed until the DLL host is wired.
pub fn native_tick() -> Result<(), String> {
    Err("Q2 native execution is not wired".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_and_identity() {
        assert!(prepare_q2_guest(String::new(), "classic".to_string()).is_err());
        assert!(prepare_q2_guest("game.dll".to_string(), "unknown".to_string()).is_err());
        let prepared = prepare_q2_guest("game_x64.dll".to_string(), "rerelease".to_string()).unwrap();
        assert_eq!(
            native_module_identity(&prepared),
            ModuleIdentity {
                module: "game_x64.dll".to_string(),
                edition: "rerelease".to_string(),
            }
        );
        assert!(native_tick().is_err());
    }

    #[test]
    fn abi_selects_edition_and_api() {
        assert_eq!(q2_guest_edition_for_abi("windows-x86-64"), "rerelease");
        assert_eq!(q2_guest_edition_for_abi("windows-i386"), "classic");
        assert_eq!(q2_guest_api_for_edition("rerelease").unwrap(), ("q2-rerelease-game", 2023));
        assert_eq!(q2_guest_api_for_edition("classic").unwrap(), ("q2-classic-game", 3));
        assert!(q2_guest_api_for_edition("unknown").is_err());
    }
}
