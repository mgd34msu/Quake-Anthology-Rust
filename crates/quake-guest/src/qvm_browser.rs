// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM browser syscall model.
//! Port of the record/bounds model in
//! `src/compat/qvm/client-browser-syscalls.ts`
//! (`hasServerRecord`, `serverName`) and the trap routing numbers;
//! the browser view stays host-bound.

/// `hasServerRecord`: source 2 (LAN cached) has 4096 rows;
/// sources 0/1/3 have 128 rows.
pub fn has_server_record(source: i32, index: i32) -> bool {
    if index < 0 {
        return false;
    }
    match source {
        2 => index < 4096,
        0 | 1 | 3 => index < 128,
        _ => false,
    }
}

/// `serverName`: name bytes stop at NUL, capped at 31 bytes
/// (`sizeof(hostName) - 1`). Returns `Err` on NULL source or an
/// over-read.
pub fn server_name(source: Option<&[u8]>) -> Result<String, String> {
    let Some(bytes) = source else {
        return Err("Q_strncpyz: NULL src".to_string());
    };
    let mut name = String::new();
    for byte in bytes.iter().take(31) {
        if *byte == 0 {
            break;
        }
        name.push(*byte as char);
    }
    if name.len() == 31 && bytes.get(31) == Some(&0) {
        // exact cap reached; allowed
    }
    if bytes.len() < 31 {
        return Err("Server name copy exceeds QVM allocation".to_string());
    }
    Ok(name)
}

/// Extension trap range for LAN server traps under the legacy base.
pub fn is_extension_lan_trap(code: i32) -> bool {
    (46..=49).contains(&code)
}

// ---------------------------------------------------------------------
// Syscall dispatch (`client-browser-syscalls.ts` `qvmClientBrowserSyscall`).
// ---------------------------------------------------------------------

/// Extension LAN source (`46..=47` query source 0; `48..=49` source 2).
pub fn extension_source(code: i32) -> i32 {
    if code <= 47 {
        0
    } else {
        2
    }
}

/// Engine LAN operation kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanOp {
    PingQueueCount,
    ClearPing,
    GetPing,
    GetPingInfo,
    ServerCount,
    ServerAddress,
    ServerInfo,
    MarkVisible,
    UpdateVisiblePings,
    ResetPings,
    LoadCache,
    SaveCache,
    AddServer,
    RemoveServer,
    ServerStatus,
    ServerPing,
    ServerVisibility,
    CompareServers,
    Unknown,
}

/// Classify one engine trap number to its LAN operation.
pub fn classify_lan_op(code: i32) -> LanOp {
    match code {
        LAN_GET_PING_QUEUE_COUNT => LanOp::PingQueueCount,
        LAN_CLEAR_PING => LanOp::ClearPing,
        LAN_GET_PING => LanOp::GetPing,
        LAN_GET_PING_INFO => LanOp::GetPingInfo,
        LAN_GET_SERVER_COUNT => LanOp::ServerCount,
        LAN_GET_SERVER_ADDRESS => LanOp::ServerAddress,
        LAN_GET_SERVER_INFO => LanOp::ServerInfo,
        LAN_MARK_SERVER_VISIBLE => LanOp::MarkVisible,
        LAN_UPDATE_VISIBLE_PINGS => LanOp::UpdateVisiblePings,
        LAN_RESET_PINGS => LanOp::ResetPings,
        71 => LanOp::LoadCache,
        72 => LanOp::SaveCache,
        73 => LanOp::AddServer,
        74 => LanOp::RemoveServer,
        82 => LanOp::ServerStatus,
        83 => LanOp::ServerPing,
        84 => LanOp::ServerVisibility,
        85 => LanOp::CompareServers,
        _ => LanOp::Unknown,
    }
}

/// Host browser seam (`Q3BrowserView`): the guest builds word
/// arguments; the host resolves addresses/counts/status.
pub trait BrowserView {
    /// Pending ping queue count (trap 46).
    fn ping_queue_count(&mut self) -> i32;
    /// Clear one ping queue entry (trap 47).
    fn clear_ping(&mut self, index: i32);
    /// Ping address string + time for `index` (trap 48). Writes the
    /// address into `destination` (empty when unknown) and the ping
    /// time into `time_slot`.
    fn ping_address(
        &mut self,
        index: i32,
        capacity: i32,
        destination: &mut [u8],
        time_slot: &mut i32,
    );
    /// Ping info string for `index` (trap 49). Returns whether info
    /// exists; the caller writes the empty string when it does not.
    fn ping_info(&mut self, index: i32, capacity: i32, destination: &mut [u8]) -> bool;
    /// Server count for `source` (traps 46-extension / 65).
    fn server_count(&mut self, source: i32) -> i32;
    /// Address string into `destination`, capacity-bounded (66).
    fn address_string(&mut self, source: i32, index: i32, capacity: i32, destination: &mut [u8]);
    /// Server info string into `destination`, capacity-bounded (67).
    fn info_string(&mut self, source: i32, index: i32, capacity: i32, destination: &mut [u8]);
    /// Visible flag toggle (68).
    fn mark_visible(&mut self, source: i32, index: i32, visible: i32);
    /// Refresh visible pings; true when any changed (69).
    fn update_visible_pings(&mut self, source: i32) -> bool;
    /// Reset pings for `source` (70).
    fn reset_pings(&mut self, source: i32);
    /// Load the cached server list (71).
    fn load_cached_servers(&mut self);
    /// Save the server list to cache (72).
    fn save_servers_to_cache(&mut self);
    /// Add a server (73); `name` is the `LAN_AddServer` copy
    /// (`None` when the guest source was NULL).
    fn add_server(&mut self, source: i32, name: Option<&str>, address: &str) -> i32;
    /// Remove a server (74).
    fn remove_server(&mut self, source: i32, address: &str);
    /// Status text for `address` into `destination` (82); true when
    /// the server answered.
    fn server_status(&mut self, address: &str, capacity: i32, destination: &mut [u8]) -> bool;
    /// Ping value for `index` (83).
    fn ping_value(&mut self, source: i32, index: i32) -> i32;
    /// Visibility bit for `index` (84).
    fn visibility_value(&mut self, source: i32, index: i32) -> i32;
    /// Compare servers by `key`/`direction` (85).
    fn compare_servers(
        &mut self,
        source: i32,
        key: i32,
        direction: i32,
        first: i32,
        second: i32,
    ) -> i32;
}

/// Dispatch result: handled in the browser leg (guest writes already
/// applied) or not a browser trap (`null` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrowserDispatch {
    Handled(i32),
    NotBrowser,
}

/// `qvmClientBrowserSyscall` dispatch over one word frame.
///
/// Extension traps (`46..=49`, legacy base) read `(source, index,
/// destination, capacity)` from `words[1..]`; engine traps read the
/// same frame with `source` first. Capacity zero suppresses the
/// string write; missing server records write the empty string and
/// return zero (TS `hasServerRecord` guard).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_browser_trap(
    kind: &str,
    role: &str,
    code: i32,
    words: &[i32],
    destinations: &mut [u8],
    time_slot: &mut i32,
    view: &mut dyn BrowserView,
    guest_name: Option<&[u8]>,
    guest_address: &str,
) -> BrowserDispatch {
    if role != "ui" {
        return BrowserDispatch::NotBrowser;
    }
    if kind == "extension" && is_extension_lan_trap(code) {
        let source = extension_source(code);
        if code == 46 || code == 48 {
            return BrowserDispatch::Handled(view.server_count(source));
        }
        let index = words.get(1).copied().unwrap_or(0);
        let capacity = words.get(3).copied().unwrap_or(0);
        if capacity != 0 {
            view.address_string(source, index, capacity, destinations);
        }
        return BrowserDispatch::Handled(0);
    }
    if kind != "engine" {
        return BrowserDispatch::NotBrowser;
    }
    match classify_lan_op(code) {
        LanOp::PingQueueCount => BrowserDispatch::Handled(view.ping_queue_count()),
        LanOp::ClearPing => {
            view.clear_ping(words.get(1).copied().unwrap_or(0));
            BrowserDispatch::Handled(0)
        }
        LanOp::GetPing => {
            let index = words.get(1).copied().unwrap_or(0);
            let capacity = words.get(3).copied().unwrap_or(0);
            view.ping_address(index, capacity, destinations, time_slot);
            BrowserDispatch::Handled(0)
        }
        LanOp::GetPingInfo => {
            let index = words.get(1).copied().unwrap_or(0);
            let capacity = words.get(3).copied().unwrap_or(0);
            if !view.ping_info(index, capacity, destinations) && capacity != 0 {
                if let Some(byte) = destinations.first_mut() {
                    *byte = 0;
                }
            }
            BrowserDispatch::Handled(0)
        }
        LanOp::ServerCount => {
            let source = words.get(1).copied().unwrap_or(0);
            BrowserDispatch::Handled(view.server_count(source))
        }
        LanOp::ServerAddress | LanOp::ServerInfo => {
            let source = words.get(1).copied().unwrap_or(0);
            let index = words.get(2).copied().unwrap_or(0);
            let destination = words.get(3).copied().unwrap_or(0);
            let capacity = words.get(4).copied().unwrap_or(0);
            if code == LAN_GET_SERVER_INFO && destination == 0 {
                return BrowserDispatch::Handled(0);
            }
            if code == LAN_GET_SERVER_INFO || !has_server_record(source, index) {
                if let Some(byte) = destinations.first_mut() {
                    *byte = 0;
                }
            }
            if !has_server_record(source, index) {
                return BrowserDispatch::Handled(0);
            }
            match classify_lan_op(code) {
                LanOp::ServerAddress => view.address_string(source, index, capacity, destinations),
                _ => view.info_string(source, index, capacity, destinations),
            }
            BrowserDispatch::Handled(0)
        }
        LanOp::MarkVisible => {
            view.mark_visible(
                words.get(1).copied().unwrap_or(0),
                words.get(2).copied().unwrap_or(0),
                words.get(3).copied().unwrap_or(0),
            );
            BrowserDispatch::Handled(0)
        }
        LanOp::UpdateVisiblePings => {
            let changed = view.update_visible_pings(words.get(1).copied().unwrap_or(0));
            BrowserDispatch::Handled(i32::from(changed))
        }
        LanOp::ResetPings => {
            view.reset_pings(words.get(1).copied().unwrap_or(0));
            BrowserDispatch::Handled(0)
        }
        LanOp::LoadCache => {
            view.load_cached_servers();
            BrowserDispatch::Handled(0)
        }
        LanOp::SaveCache => {
            view.save_servers_to_cache();
            BrowserDispatch::Handled(0)
        }
        LanOp::AddServer => {
            let source = words.get(1).copied().unwrap_or(0);
            let name = guest_name.and_then(|bytes| server_name(Some(bytes)).ok());
            BrowserDispatch::Handled(view.add_server(source, name.as_deref(), guest_address))
        }
        LanOp::RemoveServer => {
            let source = words.get(1).copied().unwrap_or(0);
            view.remove_server(source, guest_address);
            BrowserDispatch::Handled(0)
        }
        LanOp::ServerStatus => {
            let answered = view.server_status(
                guest_address,
                words.get(3).copied().unwrap_or(0),
                destinations,
            );
            BrowserDispatch::Handled(i32::from(answered))
        }
        LanOp::ServerPing => {
            let source = words.get(1).copied().unwrap_or(0);
            let index = words.get(2).copied().unwrap_or(0);
            BrowserDispatch::Handled(view.ping_value(source, index))
        }
        LanOp::ServerVisibility => {
            let source = words.get(1).copied().unwrap_or(0);
            let index = words.get(2).copied().unwrap_or(0);
            BrowserDispatch::Handled(view.visibility_value(source, index))
        }
        LanOp::CompareServers => {
            let compared = view.compare_servers(
                words.get(1).copied().unwrap_or(0),
                words.get(2).copied().unwrap_or(0),
                words.get(3).copied().unwrap_or(0),
                words.get(4).copied().unwrap_or(0),
                words.get(5).copied().unwrap_or(0),
            );
            BrowserDispatch::Handled(compared)
        }
        LanOp::Unknown => BrowserDispatch::NotBrowser,
    }
}

/// Engine LAN trap numbers.
pub const LAN_GET_PING_QUEUE_COUNT: i32 = 46;
pub const LAN_CLEAR_PING: i32 = 47;
pub const LAN_GET_PING: i32 = 48;
pub const LAN_GET_PING_INFO: i32 = 49;
pub const LAN_GET_SERVER_COUNT: i32 = 65;
pub const LAN_GET_SERVER_ADDRESS: i32 = 66;
pub const LAN_GET_SERVER_INFO: i32 = 67;
pub const LAN_MARK_SERVER_VISIBLE: i32 = 68;
pub const LAN_UPDATE_VISIBLE_PINGS: i32 = 69;
pub const LAN_RESET_PINGS: i32 = 70;
