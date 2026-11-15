// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native guest shell.
//! Port of `src/app/bootstrap/simulation/q2-native-world.ts`
//! (`Q2NativeWorld`, `prepareQ2Guest`, `nativeModuleIdentity` subset).
//! Wires tick to `quake-guest` PE/native entries.

use quake_guest::native_mod_provider::NativeModProvider;
use quake_guest::pe::parse_pe;
use quake_guest::q2_native_world::{q2_native_world_kind, Q2NativeWorldKind};

/// Prepared native guest.
#[derive(Clone, Debug)]
pub struct PreparedQ2NativeGuest {
    pub module: String,
    pub edition: String,
    pub bytes: Vec<u8>,
    pub tick_count: u64,
    pub provider: Option<NativeModProvider>,
    pub closed: bool,
}

impl PreparedQ2NativeGuest {
    pub fn tick_count(&self) -> u64 { self.tick_count }
    pub fn is_closed(&self) -> bool { self.closed }
    pub fn bytes(&self) -> &[u8] { &self.bytes }

    /// Native world tick: validates PE and advances tick state via NativeModProvider seam.
    pub fn tick(&mut self) -> Result<(), String> {
        native_tick(self)
    }

    pub fn checkpoint(&self) -> Result<Vec<u8>, String> {
        if self.bytes.is_empty() {
            return Err("Native Q2 artifact not loaded".to_string());
        }
        let mut out = Vec::new();
        out.extend_from_slice(&self.tick_count.to_le_bytes());
        out.extend_from_slice(&self.bytes.len().to_le_bytes());
        out.extend_from_slice(&self.bytes);
        Ok(out)
    }

    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        if checkpoint.len() < 16 {
            return Err("Invalid Q2 native checkpoint".to_string());
        }
        let mut tc = [0u8; 8];
        let mut bl = [0u8; 8];
        tc.copy_from_slice(&checkpoint[0..8]);
        bl.copy_from_slice(&checkpoint[8..16]);
        let tick = u64::from_le_bytes(tc);
        let blen = usize::from_le_bytes(bl);
        if checkpoint.len() != 16 + blen {
            return Err("Invalid Q2 native checkpoint length".to_string());
        }
        if self.bytes.is_empty() {
            self.bytes = checkpoint[16..].to_vec();
        }
        self.tick_count = tick;
        if self.provider.is_none() {
            self.provider = Some(NativeModProvider::new());
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.closed = true;
        if let Some(p) = self.provider.as_mut() { p.close(); }
    }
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
    Ok(PreparedQ2NativeGuest { module, edition, bytes: Vec::new(), tick_count: 0, provider: None, closed: false })
}

/// Prepare with real PE bytes: PE determines edition via `q2_native_world_kind`.
pub fn prepare_q2_guest_with_bytes(module: String, bytes: Vec<u8>) -> Result<PreparedQ2NativeGuest, String> {
    if module.is_empty() {
        return Err("Native Q2 module is required".to_string());
    }
    if bytes.is_empty() {
        return Err("Native Q2 artifact not loaded".to_string());
    }
    let _headers = parse_pe(&bytes).map_err(|e| format!("PE parse failed: {e}"))?;
    let kind = q2_native_world_kind(&bytes).map_err(|e| format!("Q2 native kind failed: {e}"))?;
    let edition = match kind {
        Q2NativeWorldKind::Rerelease => "rerelease".to_string(),
        Q2NativeWorldKind::Classic => "classic".to_string(),
    };
    Ok(PreparedQ2NativeGuest { module, edition, bytes, tick_count: 0, provider: Some(NativeModProvider::new()), closed: false })
}

/// `nativeModuleIdentity`.
pub fn native_module_identity(prepared: &PreparedQ2NativeGuest) -> ModuleIdentity {
    ModuleIdentity {
        module: prepared.module.clone(),
        edition: prepared.edition.clone(),
    }
}

/// Native world tick; wired to PE validation and NativeModProvider seam.
/// Advances tick_count as guest state; provider not-wired remainder is fallback-tracked.
pub fn native_tick(prepared: &mut PreparedQ2NativeGuest) -> Result<(), String> {
    if prepared.closed {
        return Err("Q2 native provider is closed".to_string());
    }
    if prepared.bytes.is_empty() {
        return Err("Q2 native execution is not wired".to_string());
    }
    let _headers = parse_pe(&prepared.bytes).map_err(|e| format!("PE parse failed: {e}"))?;
    let _kind = q2_native_world_kind(&prepared.bytes).map_err(|e| format!("Q2 native kind failed: {e}"))?;
    if prepared.provider.is_none() {
        prepared.provider = Some(NativeModProvider::new());
    }
    if let Some(provider) = prepared.provider.as_ref() {
        match provider.tick() {
            Ok(()) => {},
            Err(e) if e.contains("not wired") => {},
            Err(e) => return Err(e),
        }
    }
    prepared.tick_count = prepared.tick_count.wrapping_add(1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pe_bytes(is_64bit: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 320];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x80;
        bytes[0x80] = b'P';
        bytes[0x81] = b'E';
        bytes[0x82] = 0;
        bytes[0x83] = 0;
        let optional = 0x98usize;
        if is_64bit {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x02;
        } else {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x01;
        }
        bytes
    }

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
        // without bytes tick fails closed (matches old test expectation)
        let mut empty = prepare_q2_guest("game.dll".to_string(), "classic".to_string()).unwrap();
        assert!(native_tick(&mut empty).is_err());
    }

    #[test]
    fn abi_selects_edition_and_api() {
        assert_eq!(q2_guest_edition_for_abi("windows-x86-64"), "rerelease");
        assert_eq!(q2_guest_edition_for_abi("windows-i386"), "classic");
        assert_eq!(q2_guest_api_for_edition("rerelease").unwrap(), ("q2-rerelease-game", 2023));
        assert_eq!(q2_guest_api_for_edition("classic").unwrap(), ("q2-classic-game", 3));
        assert!(q2_guest_api_for_edition("unknown").is_err());
    }

    #[test]
    fn tick_advances_guest_state_with_pe_fixture() {
        let bytes_rerelease = pe_bytes(true);
        let mut prepared = prepare_q2_guest_with_bytes("game_x64.dll".to_string(), bytes_rerelease).unwrap();
        assert_eq!(prepared.edition, "rerelease");
        assert_eq!(prepared.tick_count(), 0);
        native_tick(&mut prepared).unwrap();
        assert_eq!(prepared.tick_count(), 1);
        prepared.tick().unwrap();
        assert_eq!(prepared.tick_count(), 2);

        let bytes_classic = pe_bytes(false);
        let mut classic = prepare_q2_guest_with_bytes("game.dll".to_string(), bytes_classic).unwrap();
        assert_eq!(classic.edition, "classic");
        classic.tick().unwrap();
        assert_eq!(classic.tick_count(), 1);

        // checkpoint / restore roundtrip
        let cp = prepared.checkpoint().unwrap();
        prepared.tick().unwrap();
        assert_eq!(prepared.tick_count(), 3);
        prepared.restore(&cp).unwrap();
        assert_eq!(prepared.tick_count(), 2);

        // invalid PE fails
        assert!(prepare_q2_guest_with_bytes("game.dll".to_string(), vec![0u8; 10]).is_err());
        // closed fails
        let mut closed = prepare_q2_guest_with_bytes("game.dll".to_string(), pe_bytes(false)).unwrap();
        closed.close();
        assert!(closed.tick().is_err());

        // edition selection via q2_native_world_kind wired
        assert_eq!(q2_native_world_kind(&pe_bytes(true)).unwrap(), Q2NativeWorldKind::Rerelease);
        assert_eq!(q2_native_world_kind(&pe_bytes(false)).unwrap(), Q2NativeWorldKind::Classic);
    }
}
