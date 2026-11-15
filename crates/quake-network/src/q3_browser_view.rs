// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q3_browser_view; in crates/quake-network/src/lib.rs
//! Q3 server browser view (`cl_ui.c` / `cl_main.c` list semantics).
//! Port of `src/network/q3/browser-view.ts` (`Q3BrowserView` over
//! the shared discovery browser): LAN/master/favorite/direct lists,
//! ping and status request slots, ABI row accessors, cache load/save.
//!
//! Divergences: TS `resolveQ3` / `requestQ3Master` / cache load+save
//! are async; there is no async runtime in scope, so
//! [`Q3BrowserHost`] is synchronous (the crate's established
//! blocking adaptation, cf. `endpoint::resolve_address`). TS
//! `DiscoveryRequestHandle` is a symbol; here it is a `u64`. TS
//! `compareText` sign-extends via signed char; [`compare_text`]
//! mirrors that exactly (`common_kernels::case_compare` differs for
//! non-ASCII and is not reused).

use std::collections::{HashMap, HashSet};

use crate::common_kernels::{q3_browser_capacity, strncpyz};
use crate::endpoint::{address_key, NetworkAddress};
use crate::q3_admission::info_set;
use crate::q3_discovery::ServerStatusView;
use crate::q3_tokenize::source_command_text;
use quake_core::numeric::native_atoi;

/// Canonical list state (`Q3BrowserHost.q3List` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BrowserListState {
    pub addresses: Vec<NetworkAddress>,
    pub pending: bool,
    pub generation: i64,
    pub reset_generation: i64,
}

/// Discovery request outcome (`DiscoveryRequestResult` in TS
/// `services/discovery.ts`, without the unused envelope fields).
#[derive(Clone, Debug, PartialEq)]
pub enum DiscoveryResult {
    Pending,
    Completed {
        status: ServerStatusView,
        ping_milliseconds: i64,
    },
    Expired,
    Cancelled,
}

/// `Q3BrowserCacheRow` in `src/network/q3/browser-view.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BrowserCacheRow {
    pub address: NetworkAddress,
    pub name: String,
    pub visible: i32,
    pub ping: i32,
}

/// `Q3BrowserCacheList` in `src/network/q3/browser-view.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BrowserCacheList {
    pub source: i32,
    pub rows: Vec<Q3BrowserCacheRow>,
}

/// `Q3BrowserCacheView` in `src/network/q3/browser-view.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BrowserCacheView {
    pub lists: Vec<Q3BrowserCacheList>,
}

/// `Q3BrowserHost` in `src/network/q3/browser-view.ts` (synchronous
/// adaptation): the shared discovery browser plus the Q3 list /
/// cache / resolve seams. `request` mirrors
/// `ServerBrowser.request(address, now, kind, null)` — the view
/// always passes a null timeout, so the trait has no timeout
/// parameter. `request_result` / `entry_status` take `&self`
/// (TS reads) while `request` / `release_request` take `&mut self`.
pub trait Q3BrowserHost {
    fn entry_status(&self, address: &NetworkAddress) -> Option<ServerStatusView>;
    fn request(&mut self, address: &NetworkAddress, now: i64, kind: &str) -> Option<u64>;
    fn request_result(&self, handle: u64) -> Option<DiscoveryResult>;
    fn release_request(&mut self, handle: u64);
    fn q3_list(&self, source: i32) -> Q3BrowserListState;
    fn resolve_q3(&mut self, text: &str) -> Option<NetworkAddress>;
    fn add_q3(&mut self, source: i32, address: &NetworkAddress);
    fn remove_q3(&mut self, source: i32, address: &NetworkAddress);
    fn scan_q3(&mut self);
    fn request_q3_master(
        &mut self,
        source: i32,
        remote: &str,
        protocol: i32,
        keywords: &[String],
    ) -> Result<(), String>;
    fn load_q3_cache(&mut self) -> Result<Option<Q3BrowserCacheView>, String>;
    fn save_q3_cache(&mut self, view: &Q3BrowserCacheView) -> Result<(), String>;
    fn assert_open(&self) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
struct BrowserRow {
    address: Option<NetworkAddress>,
    name: String,
    visible: i32,
    ping: i32,
}

#[derive(Clone, Debug)]
struct BrowserList {
    rows: Vec<BrowserRow>,
    seen: HashSet<String>,
    overflow: Vec<NetworkAddress>,
    count: usize,
    generation: i64,
    reset_generation: i64,
    pending: bool,
}

#[derive(Clone, Debug)]
struct PingSlot {
    address: Option<NetworkAddress>,
    handle: Option<u64>,
    start: i64,
    info: String,
    published: bool,
}

#[derive(Clone, Debug)]
struct StatusSlot {
    address: Option<NetworkAddress>,
    handle: Option<u64>,
    start: i64,
    retrieved: bool,
    print: bool,
}

fn empty_row() -> BrowserRow {
    BrowserRow {
        address: None,
        name: String::new(),
        visible: 0,
        ping: 0,
    }
}

fn same_option(address: &Option<NetworkAddress>, target: &NetworkAddress) -> bool {
    address
        .as_ref()
        .is_some_and(|stored| address_key(stored, true) == address_key(target, true))
}

fn truncate(text: &str, maximum: usize) -> String {
    text.chars().take(maximum).collect()
}

/// `compareText` in `src/network/q3/browser-view.ts`: signed-char
/// sign extension, `a-z` folds to `A-Z` on difference, NUL
/// terminator.
fn compare_text(left: &str, right: &str) -> i32 {
    let left_codes: Vec<i32> = left
        .chars()
        .map(|character| character as i32 as i8 as i32)
        .collect();
    let right_codes: Vec<i32> = right
        .chars()
        .map(|character| character as i32 as i8 as i32)
        .collect();
    for index in 0..=left_codes.len().max(right_codes.len()) {
        let mut a = left_codes.get(index).copied().unwrap_or(0);
        let mut b = right_codes.get(index).copied().unwrap_or(0);
        if a != b {
            if (97..=122).contains(&a) {
                a -= 32;
            }
            if (97..=122).contains(&b) {
                b -= 32;
            }
            if a != b {
                return if a < b { -1 } else { 1 };
            }
        }
        if a == 0 {
            return 0;
        }
    }
    0
}

fn rule_value(status: Option<&ServerStatusView>, key: &str) -> String {
    status
        .and_then(|status| {
            status
                .rules
                .iter()
                .find(|(rule, _)| rule == key)
                .map(|(_, value)| value.clone())
        })
        .unwrap_or_default()
}

/// `Q3BrowserView` in `src/network/q3/browser-view.ts`.
/// `now` / `max_ping` / `status_resend_time` / `print` mirror
/// `Q3BrowserViewOptions` as callables.
pub struct Q3BrowserView<H, N, M, S, P> {
    host: H,
    now: N,
    max_ping: M,
    status_resend_time: S,
    print: P,
    lists: HashMap<i32, BrowserList>,
    pings: Vec<PingSlot>,
    statuses: Vec<StatusSlot>,
    closed: bool,
    generation: i64,
}

impl<H, N, M, S, P> Q3BrowserView<H, N, M, S, P>
where
    H: Q3BrowserHost,
    N: FnMut() -> i64,
    M: FnMut() -> i64,
    S: FnMut() -> i64,
    P: FnMut(&str),
{
    pub fn new(host: H, now: N, max_ping: M, status_resend_time: S, print: P) -> Self {
        let mut lists = HashMap::new();
        for source in [0i32, 1, 2, 3] {
            lists.insert(
                source,
                BrowserList {
                    rows: (0..q3_browser_capacity(source)).map(|_| empty_row()).collect(),
                    seen: HashSet::new(),
                    overflow: Vec::new(),
                    count: 0,
                    generation: -1,
                    reset_generation: -1,
                    pending: false,
                },
            );
        }
        Self {
            host,
            now,
            max_ping,
            status_resend_time,
            print,
            lists,
            pings: (0..32)
                .map(|_| PingSlot {
                    address: None,
                    handle: None,
                    start: 0,
                    info: String::new(),
                    published: false,
                })
                .collect(),
            statuses: (0..16)
                .map(|_| StatusSlot {
                    address: None,
                    handle: None,
                    start: 0,
                    retrieved: true,
                    print: false,
                })
                .collect(),
            closed: false,
            generation: 0,
        }
    }

    fn entry(&self, generation: i64) -> Result<(), String> {
        if self.closed || generation != self.generation {
            return Err("Q3 browser view operation completed after close".to_string());
        }
        self.host.assert_open()
    }

    /// `list(source)`: syncs one list from the canonical browser
    /// state. `Ok(false)` mirrors the TS `null` for invalid sources.
    fn sync_list(&mut self, source: i32) -> Result<bool, String> {
        self.entry(self.generation)?;
        if !(0..=3).contains(&source) {
            return Ok(false);
        }
        if !self.lists.contains_key(&source) {
            return Err("Missing Q3 browser list".to_string());
        }
        let state = self.host.q3_list(source);
        let list = self.lists.get_mut(&source).unwrap();
        list.pending = state.pending;
        if list.generation == state.generation {
            return Ok(true);
        }
        let resetting = state.reset_generation != list.reset_generation;
        let previous: Vec<BrowserRow> = if resetting {
            Vec::new()
        } else {
            list.rows[..list.count].to_vec()
        };
        if resetting {
            list.seen.clear();
            list.overflow.clear();
            for row in list.rows.iter_mut() {
                row.address = None;
                row.name.clear();
                row.ping = 0;
            }
        }
        let mut count = 0usize;
        if source == 2 {
            let addresses: Vec<NetworkAddress> =
                state.addresses.iter().take(8192).cloned().collect();
            let keys: HashSet<String> =
                addresses.iter().map(|address| address_key(address, true)).collect();
            list.seen.retain(|key| keys.contains(key));
            for row in &previous {
                if row
                    .address
                    .as_ref()
                    .is_some_and(|address| keys.contains(&address_key(address, true)))
                {
                    list.rows[count] = row.clone();
                    count += 1;
                }
            }
            let active: HashSet<String> = list.rows[..count]
                .iter()
                .filter_map(|row| {
                    row.address
                        .as_ref()
                        .map(|address| address_key(address, true))
                })
                .collect();
            list.overflow.retain(|address| {
                let key = address_key(address, true);
                keys.contains(&key) && !active.contains(&key)
            });
            for address in addresses {
                let key = address_key(&address, true);
                if list.seen.contains(&key) {
                    continue;
                }
                list.seen.insert(key);
                if count < list.rows.len() {
                    let visible = list.rows[count].visible;
                    list.rows[count] = BrowserRow {
                        address: Some(address),
                        name: String::new(),
                        visible,
                        ping: -1,
                    };
                    count += 1;
                } else if list.overflow.len() < 4096 {
                    list.overflow.push(address);
                }
            }
        } else {
            let total = list.rows.len();
            for address in state.addresses.iter().take(total) {
                let old = previous
                    .iter()
                    .find(|row| same_option(&row.address, address))
                    .cloned();
                let current_visible = list.rows[count].visible;
                list.rows[count] = match old {
                    Some(old) => old,
                    None => BrowserRow {
                        address: Some(address.clone()),
                        name: String::new(),
                        visible: current_visible,
                        ping: -1,
                    },
                };
                count += 1;
            }
        }
        list.count = count;
        list.generation = state.generation;
        list.reset_generation = state.reset_generation;
        Ok(true)
    }

    /// `row(source, index)`: cloned row or `None` for invalid
    /// sources / indexes.
    fn get_row(&mut self, source: i32, index: i32) -> Result<Option<BrowserRow>, String> {
        if !self.sync_list(source)? {
            return Ok(None);
        }
        if index < 0 {
            return Ok(None);
        }
        let list = self.lists.get(&source).unwrap();
        Ok(list.rows.get(index as usize).cloned())
    }

    fn row_status(&self, row: &BrowserRow) -> Option<ServerStatusView> {
        row.address.as_ref().and_then(|address| self.host.entry_status(address))
    }

    fn row_name(&self, row: &BrowserRow) -> Result<String, String> {
        let status = self.row_status(row);
        let raw = status
            .as_ref()
            .map(|status| status.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                if row.name.is_empty() {
                    None
                } else {
                    Some(row.name.clone())
                }
            })
            .or_else(|| row.address.as_ref().map(|address| address_key(address, true)))
            .unwrap_or_default();
        Ok(truncate(&source_command_text(&raw)?, 31))
    }

    /// `info(pairs)`: `setInfoValue` never emits its print sink, so
    /// the TS print+entry callback cannot fire; liveness is checked
    /// at entry.
    fn build_info(&self, pairs: &[(String, String)]) -> Result<String, String> {
        let mut result = String::new();
        for (key, value) in pairs {
            result = info_set(&result, key, value)?;
        }
        Ok(result)
    }

    /// `getServerCount(source)`.
    pub fn get_server_count(&mut self, source: i32) -> Result<i32, String> {
        if !self.sync_list(source)? {
            return Ok(0);
        }
        let list = self.lists.get(&source).unwrap();
        Ok(if list.pending {
            -1
        } else {
            list.count as i32
        })
    }

    /// `getServerAddressString(source, index, size, write?)`.
    pub fn get_server_address_string(
        &mut self,
        source: i32,
        index: i32,
        size: usize,
        mut write: Option<&mut dyn FnMut(String)>,
    ) -> Result<String, String> {
        let Some(row) = self.get_row(source, index)? else {
            return Ok(String::new());
        };
        let text = match row.address.as_ref() {
            None => "bot".to_string(),
            Some(address) => address_key(address, true),
        };
        if let Some(write) = write.as_deref_mut() {
            write(text.clone());
        }
        strncpyz(&text, size)
    }

    /// `getServerInfo(source, index, size, write?)`.
    pub fn get_server_info(
        &mut self,
        source: i32,
        index: i32,
        size: usize,
        mut write: Option<&mut dyn FnMut(String)>,
    ) -> Result<String, String> {
        let Some(row) = self.get_row(source, index)? else {
            return Ok(String::new());
        };
        let status = self.row_status(&row);
        let rules = status.as_ref();
        let text = self.build_info(&[
            ("hostname".to_string(), self.row_name(&row)?),
            (
                "mapname".to_string(),
                truncate(
                    &source_command_text(status.as_ref().map(|status| status.map.as_str()).unwrap_or(""))?,
                    31,
                ),
            ),
            (
                "clients".to_string(),
                status.as_ref().map(|status| status.players).unwrap_or(0).to_string(),
            ),
            (
                "sv_maxclients".to_string(),
                status.as_ref().map(|status| status.max_players).unwrap_or(0).to_string(),
            ),
            ("ping".to_string(), row.ping.to_string()),
            (
                "minping".to_string(),
                native_atoi(&rule_value(rules, "minping")).to_string(),
            ),
            (
                "maxping".to_string(),
                native_atoi(&rule_value(rules, "maxping")).to_string(),
            ),
            (
                "game".to_string(),
                truncate(&source_command_text(&rule_value(rules, "game"))?, 31),
            ),
            (
                "gametype".to_string(),
                native_atoi(&rule_value(rules, "gametype")).to_string(),
            ),
            (
                "nettype".to_string(),
                if row.address.is_none() { "0" } else { "1" }.to_string(),
            ),
            (
                "addr".to_string(),
                match row.address.as_ref() {
                    None => "bot".to_string(),
                    Some(address) => address_key(address, true),
                },
            ),
            (
                "punkbuster".to_string(),
                native_atoi(&rule_value(rules, "punkbuster")).to_string(),
            ),
        ])?;
        if let Some(write) = write.as_deref_mut() {
            write(text.clone());
        }
        strncpyz(&text, size)
    }

    /// `getServerPing(source, index)`.
    pub fn get_server_ping(&mut self, source: i32, index: i32) -> Result<i32, String> {
        Ok(self.get_row(source, index)?.map(|row| row.ping).unwrap_or(-1))
    }

    /// `markServerVisibleValue(source, index, visible)`.
    pub fn mark_server_visible_value(
        &mut self,
        source: i32,
        index: i32,
        visible: i32,
    ) -> Result<(), String> {
        if !self.sync_list(source)? {
            return Ok(());
        }
        let list = self.lists.get_mut(&source).unwrap();
        if index == -1 {
            for row in list.rows.iter_mut() {
                row.visible = visible;
            }
        } else if let Some(row) = list.rows.get_mut(index as usize) {
            row.visible = visible;
        }
        Ok(())
    }

    /// `serverVisibilityValue(source, index)`.
    pub fn server_visibility_value(&mut self, source: i32, index: i32) -> Result<i32, String> {
        Ok(self.get_row(source, index)?.map(|row| row.visible).unwrap_or(0))
    }

    /// `resetPings(source)`.
    pub fn reset_pings(&mut self, source: i32) -> Result<(), String> {
        if self.sync_list(source)? {
            let list = self.lists.get_mut(&source).unwrap();
            for row in list.rows.iter_mut() {
                row.ping = -1;
            }
        }
        Ok(())
    }

    /// `compareServers(source, key, direction, first, second)`.
    pub fn compare_servers(
        &mut self,
        source: i32,
        key: i32,
        direction: i32,
        first: i32,
        second: i32,
    ) -> Result<i32, String> {
        let Some(a) = self.get_row(source, first)? else {
            return Ok(0);
        };
        let Some(b) = self.get_row(source, second)? else {
            return Ok(0);
        };
        let status_a = self.row_status(&a);
        let status_b = self.row_status(&b);
        let compared = if key == 0 {
            compare_text(&self.row_name(&a)?, &self.row_name(&b)?)
        } else if key == 1 {
            compare_text(
                &truncate(status_a.as_ref().map(|status| status.map.as_str()).unwrap_or(""), 31),
                &truncate(status_b.as_ref().map(|status| status.map.as_str()).unwrap_or(""), 31),
            )
        } else {
            let left = if key == 2 {
                status_a.as_ref().map(|status| status.players).unwrap_or(0)
            } else if key == 3 {
                native_atoi(&rule_value(status_a.as_ref(), "gametype"))
            } else if key == 4 {
                a.ping
            } else {
                0
            };
            let right = if key == 2 {
                status_b.as_ref().map(|status| status.players).unwrap_or(0)
            } else if key == 3 {
                native_atoi(&rule_value(status_b.as_ref(), "gametype"))
            } else if key == 4 {
                b.ping
            } else {
                0
            };
            if left < right {
                -1
            } else if left > right {
                1
            } else {
                0
            }
        };
        Ok(if direction == 0 || compared == 0 {
            compared
        } else {
            -compared
        })
    }

    /// `addServer(source, name, address)` (synchronous).
    pub fn add_server(
        &mut self,
        source: i32,
        name: impl FnOnce() -> String,
        address: impl FnOnce() -> String,
    ) -> Result<i32, String> {
        if !self.sync_list(source)? {
            return Ok(-1);
        }
        let count = self.lists.get(&source).unwrap().count;
        let rows_len = self.lists.get(&source).unwrap().rows.len();
        if count >= rows_len {
            return Ok(-1);
        }
        let generation = self.generation;
        let resolved = self.host.resolve_q3(&address());
        self.entry(generation)?;
        // An unresolvable address is a refusal for the UI, not a
        // fault of the VM call.
        let Some(resolved) = resolved else {
            return Ok(-1);
        };
        let exists = {
            let list = self.lists.get(&source).unwrap();
            list.rows[..list.count]
                .iter()
                .any(|row| same_option(&row.address, &resolved))
        };
        if exists {
            return Ok(0);
        }
        let list = self.lists.get(&source).unwrap();
        if list.count >= list.rows.len() {
            return Ok(-1);
        }
        let name = truncate(&source_command_text(&name())?, 31);
        {
            let list = self.lists.get_mut(&source).unwrap();
            let row = &mut list.rows[list.count];
            row.address = Some(resolved.clone());
            row.name = name;
            row.visible = 1;
            list.count += 1;
            list.seen.insert(address_key(&resolved, true));
        }
        self.host.add_q3(source, &resolved);
        let generation = self.host.q3_list(source).generation;
        self.lists.get_mut(&source).unwrap().generation = generation;
        Ok(1)
    }

    /// `removeServer(source, address)` (synchronous).
    pub fn remove_server(
        &mut self,
        source: i32,
        address: impl FnOnce() -> String,
    ) -> Result<(), String> {
        if !self.sync_list(source)? {
            return Ok(());
        }
        let generation = self.generation;
        let resolved = self.host.resolve_q3(&address());
        self.entry(generation)?;
        let Some(resolved) = resolved else {
            return Ok(());
        };
        let position = {
            let list = self.lists.get(&source).unwrap();
            list.rows[..list.count]
                .iter()
                .position(|row| same_option(&row.address, &resolved))
        };
        let Some(index) = position else {
            return Ok(());
        };
        self.host.remove_q3(source, &resolved);
        {
            let list = self.lists.get_mut(&source).unwrap();
            for next in index..list.count - 1 {
                list.rows[next] = list.rows[next + 1].clone();
            }
            list.count -= 1;
            list.seen.remove(&address_key(&resolved, true));
        }
        let generation = self.host.q3_list(source).generation;
        self.lists.get_mut(&source).unwrap().generation = generation;
        Ok(())
    }

    fn release(&mut self, handle: Option<u64>) {
        if let Some(handle) = handle {
            self.host.release_request(handle);
        }
    }

    fn publish_ping(&mut self, address: &NetworkAddress, ping: i64) -> Result<(), String> {
        for source in [0i32, 1, 2, 3] {
            if self.sync_list(source)? {
                let list = self.lists.get_mut(&source).unwrap();
                for row in list.rows.iter_mut() {
                    if same_option(&row.address, address) {
                        row.ping = ping as i32;
                    }
                }
            }
        }
        Ok(())
    }

    /// `getPingQueueCount()`.
    pub fn get_ping_queue_count(&mut self) -> Result<usize, String> {
        self.entry(self.generation)?;
        Ok(self.pings.iter().filter(|slot| slot.address.is_some()).count())
    }

    /// `clearPing(index)`.
    pub fn clear_ping(&mut self, index: i32) -> Result<(), String> {
        self.entry(self.generation)?;
        if index < 0 || index as usize >= self.pings.len() {
            return Ok(());
        }
        let index = index as usize;
        let handle = self.pings[index].handle;
        self.release(handle);
        self.pings[index].address = None;
        self.pings[index].handle = None;
        Ok(())
    }

    fn ping_time(&mut self, index: usize) -> i64 {
        let handle = self.pings[index].handle;
        let result = match handle {
            Some(handle) => self.host.request_result(handle),
            None => None,
        };
        let Some(DiscoveryResult::Completed {
            status,
            ping_milliseconds,
        }) = result
        else {
            return 0;
        };
        let mut text = String::new();
        for (key, value) in &status.rules {
            text.push_str(&format!("\\{key}\\{value}"));
        }
        // Any server on the network can send this text, so one too
        // long for an info string just leaves the row blank.
        self.pings[index].info = match info_set(&text, "nettype", "1") {
            Ok(value) => value,
            Err(_) => String::new(),
        };
        ping_milliseconds + 1
    }

    /// `getPing(index, size, write?)`.
    pub fn get_ping(
        &mut self,
        index: i32,
        size: usize,
        mut write: Option<&mut dyn FnMut(Option<String>)>,
    ) -> Result<(String, i64), String> {
        self.entry(self.generation)?;
        if index < 0 || index as usize >= self.pings.len() {
            if let Some(write) = write.as_deref_mut() {
                write(None);
            }
            return Ok((String::new(), 0));
        }
        let index = index as usize;
        let Some(address) = self.pings[index].address.clone() else {
            if let Some(write) = write.as_deref_mut() {
                write(None);
            }
            return Ok((String::new(), 0));
        };
        let text = address_key(&address, true);
        if let Some(write) = write.as_deref_mut() {
            write(Some(text.clone()));
        }
        let copied = strncpyz(&text, size)?;
        let measured = self.ping_time(index);
        let start = self.pings[index].start;
        let elapsed = (self.now)() - start;
        let time = if measured != 0 {
            measured
        } else if elapsed < 100.max((self.max_ping)()) {
            0
        } else {
            elapsed
        };
        self.publish_ping(&address, measured)?;
        Ok((copied, time))
    }

    /// `sourcePingInfo(index, size, write?)`.
    pub fn source_ping_info(
        &mut self,
        index: i32,
        size: usize,
        mut write: Option<&mut dyn FnMut(String)>,
    ) -> Result<Option<String>, String> {
        self.entry(self.generation)?;
        if index < 0
            || index as usize >= self.pings.len()
            || self.pings[index as usize].address.is_none()
        {
            return Ok(None);
        }
        self.ping_time(index as usize);
        let info = self.pings[index as usize].info.clone();
        if let Some(write) = write.as_deref_mut() {
            write(info.clone());
        }
        Ok(Some(strncpyz(&info, size)?))
    }

    fn start_ping(&mut self, index: usize, address: NetworkAddress) {
        let handle = self.pings[index].handle;
        self.release(handle);
        self.pings[index].address = Some(address.clone());
        let now = (self.now)();
        self.pings[index].start = now;
        self.pings[index].published = false;
        // A failed send leaves the slot pending to time out like a
        // lost packet; the source ignores send failures.
        self.pings[index].handle = self.host.request(&address, now, "info");
    }

    /// `updateVisiblePings(source)`.
    pub fn update_visible_pings(&mut self, source: i32) -> Result<bool, String> {
        if !self.sync_list(source)? {
            return Ok(false);
        }
        let count_rows = self.lists.get(&source).unwrap().count;
        let mut count = self.get_ping_queue_count()?;
        let mut active = false;
        for position in 0..count_rows {
            let (visible, ping, address) = {
                let list = self.lists.get(&source).unwrap();
                let row = &list.rows[position];
                (row.visible, row.ping, row.address.clone())
            };
            if visible == 0 {
                continue;
            }
            if source == 2 && ping == 0 {
                let popped = {
                    let list = self.lists.get_mut(&source).unwrap();
                    list.overflow.pop()
                };
                if let Some(address) = popped {
                    let list = self.lists.get_mut(&source).unwrap();
                    list.rows[position].address = Some(address);
                    list.rows[position].name.clear();
                    list.rows[position].ping = -1;
                }
                continue;
            }
            let Some(address) = address else {
                continue;
            };
            if ping != -1
                || self
                    .pings
                    .iter()
                    .any(|slot| same_option(&slot.address, &address))
            {
                continue;
            }
            // `cl_main.c` tests the queue limit only for rows that
            // need a ping, so later ping 0 rows still consume
            // overflow addresses.
            if count >= 32 {
                break;
            }
            let Some(slot_index) = self.pings.iter().position(|slot| slot.address.is_none())
            else {
                break;
            };
            self.start_ping(slot_index, address);
            count += 1;
            active = true;
        }
        if count != 0 {
            active = true;
        }
        for index in 0..self.pings.len() {
            if self.pings[index].address.is_some() && self.get_ping(index as i32, 1024, None)?.1 != 0
            {
                self.clear_ping(index as i32)?;
            }
        }
        Ok(active)
    }

    /// `localServers()`.
    pub fn local_servers(&mut self) -> Result<(), String> {
        self.entry(self.generation)?;
        self.host.scan_q3();
        self.sync_list(0)?;
        Ok(())
    }

    /// `globalServers(source, remote, protocol, keywords)` (synchronous).
    pub fn global_servers(
        &mut self,
        source: i32,
        remote: &str,
        protocol: i32,
        keywords: &[String],
    ) -> Result<(), String> {
        self.entry(self.generation)?;
        let generation = self.generation;
        self.host
            .request_q3_master(source, remote, protocol, keywords)?;
        self.entry(generation)?;
        self.sync_list(source)?;
        Ok(())
    }

    /// `ping(address)` (synchronous).
    pub fn ping(&mut self, address: &str) -> Result<(), String> {
        self.entry(self.generation)?;
        let generation = self.generation;
        let resolved = self.host.resolve_q3(address);
        self.entry(generation)?;
        let Some(resolved) = resolved else {
            return Ok(());
        };
        let now = (self.now)();
        let mut slot_index: Option<usize> = None;
        for index in 0..self.pings.len() {
            if self.pings[index].address.is_none() {
                slot_index = Some(index);
                break;
            }
            let time = self.ping_time(index);
            let start = self.pings[index].start;
            if time == 0 {
                if now - start >= 500 {
                    slot_index = Some(index);
                    break;
                }
            } else if time >= 500 {
                slot_index = Some(index);
                break;
            }
        }
        let slot_index = match slot_index {
            Some(index) => index,
            None => {
                let mut oldest = 0usize;
                for (index, slot) in self.pings.iter().enumerate() {
                    if slot.start < self.pings[oldest].start {
                        oldest = index;
                    }
                }
                oldest
            }
        };
        self.start_ping(slot_index, resolved.clone());
        self.publish_ping(&resolved, 0)?;
        Ok(())
    }

    fn status_slot_index(&self, address: &NetworkAddress) -> usize {
        if let Some(index) = self
            .statuses
            .iter()
            .position(|slot| same_option(&slot.address, address))
        {
            return index;
        }
        if let Some(index) = self
            .statuses
            .iter()
            .position(|slot| slot.retrieved)
        {
            return index;
        }
        let mut oldest = 0usize;
        for (index, slot) in self.statuses.iter().enumerate() {
            if slot.start < self.statuses[oldest].start {
                oldest = index;
            }
        }
        oldest
    }

    fn status_text(status: &ServerStatusView) -> String {
        let mut text = String::new();
        for (key, value) in &status.rules {
            text.push_str(&format!("\\{key}\\{value}"));
        }
        text = format!("{}\\", truncate(&text, 8191));
        for (name, score, ping) in &status.player_details {
            text = truncate(&format!("{text}\\{score} {ping} \"{name}\""), 8191);
        }
        truncate(&format!("{text}\\"), 8191)
    }

    fn start_status(&mut self, index: usize, address: NetworkAddress) {
        let handle = self.statuses[index].handle;
        self.release(handle);
        self.statuses[index].address = Some(address.clone());
        let now = (self.now)();
        self.statuses[index].start = now;
        self.statuses[index].retrieved = false;
        // A failed send leaves the request unretrieved with no
        // handle, so the next call resends it.
        self.statuses[index].handle = self.host.request(&address, now, "status");
    }

    /// `serverStatus(address, size, write?)` (synchronous).
    pub fn server_status(
        &mut self,
        address: Option<&str>,
        size: Option<usize>,
        mut write: Option<&mut dyn FnMut(String)>,
    ) -> Result<Option<String>, String> {
        self.entry(self.generation)?;
        let Some(address) = address else {
            for index in 0..self.statuses.len() {
                let handle = self.statuses[index].handle;
                self.release(handle);
                self.statuses[index].handle = None;
                self.statuses[index].address = None;
                self.statuses[index].retrieved = true;
                self.statuses[index].print = false;
            }
            return Ok(None);
        };
        let generation = self.generation;
        let resolved = self.host.resolve_q3(address);
        self.entry(generation)?;
        let Some(resolved) = resolved else {
            return Ok(None);
        };
        let Some(size) = size else {
            // `CL_ServerStatus` only marks the slot retrieved,
            // keeping its address and cached result.
            let index = self.status_slot_index(&resolved);
            self.statuses[index].retrieved = true;
            self.statuses[index].print = false;
            return Ok(None);
        };
        let index = self.status_slot_index(&resolved);
        let same = same_option(&self.statuses[index].address, &resolved);
        if !same && !self.statuses[index].retrieved {
            return Ok(None);
        }
        let handle = self.statuses[index].handle;
        let result = match handle {
            Some(handle) => self.host.request_result(handle),
            None => None,
        };
        if same {
            if let Some(DiscoveryResult::Completed { status, .. }) = result {
                let text = Self::status_text(&status);
                if let Some(write) = write.as_deref_mut() {
                    write(text.clone());
                }
                let value = strncpyz(&text, size)?;
                self.statuses[index].retrieved = true;
                self.statuses[index].start = 0;
                return Ok(Some(value));
            }
        }
        let resend_after = (self.status_resend_time)();
        let start = self.statuses[index].start;
        if !same
            || self.statuses[index].handle.is_none()
            || start < (self.now)() - resend_after
        {
            self.statuses[index].print = false;
            self.start_status(index, resolved);
        }
        Ok(None)
    }

    /// `serverStatusCommand(address)` (synchronous).
    pub fn server_status_command(&mut self, address: &str) -> Result<(), String> {
        self.entry(self.generation)?;
        let generation = self.generation;
        let resolved = self.host.resolve_q3(address);
        self.entry(generation)?;
        let Some(resolved) = resolved else {
            return Ok(());
        };
        let index = self.status_slot_index(&resolved);
        self.start_status(index, resolved);
        self.statuses[index].print = true;
        Ok(())
    }

    /// `poll()`.
    pub fn poll(&mut self) -> Result<(), String> {
        self.entry(self.generation)?;
        for index in 0..self.pings.len() {
            if self.pings[index].address.is_none() || self.pings[index].published {
                continue;
            }
            let Some(address) = self.pings[index].address.clone() else {
                continue;
            };
            let time = self.ping_time(index);
            if time != 0 {
                self.publish_ping(&address, time)?;
                self.pings[index].published = true;
            }
        }
        for index in 0..self.statuses.len() {
            if !self.statuses[index].print || self.statuses[index].handle.is_none() {
                continue;
            }
            let Some(handle) = self.statuses[index].handle else {
                continue;
            };
            let result = self.host.request_result(handle);
            let Some(DiscoveryResult::Completed { status, .. }) = result else {
                continue;
            };
            (self.print)("Server settings:\n");
            for (key, value) in &status.rules {
                let line = format!("{key:<24}{value}\n");
                (self.print)(&line);
            }
            (self.print)("\nPlayers:\nnum: score: ping: name:\n");
            for (number, (name, score, ping)) in status.player_details.iter().enumerate() {
                let line = format!("{number:<2}   {score:<3}    {ping:<3}   \"{name}\"\n");
                (self.print)(&line);
            }
            self.statuses[index].print = false;
            self.statuses[index].retrieved = true;
            self.entry(self.generation)?;
        }
        Ok(())
    }

    /// `loadCachedServers()` (synchronous).
    pub fn load_cached_servers(&mut self) -> Result<(), String> {
        self.entry(self.generation)?;
        let generation = self.generation;
        let cache = self.host.load_q3_cache()?;
        self.entry(generation)?;
        for source in [1i32, 2, 3] {
            if !self.sync_list(source)? {
                continue;
            }
            let Some(saved) = cache
                .as_ref()
                .and_then(|cache| cache.lists.iter().find(|list| list.source == source))
            else {
                continue;
            };
            if source == 2 {
                let canonical = self.host.q3_list(source).addresses;
                let keys: HashSet<String> =
                    canonical.iter().map(|address| address_key(address, true)).collect();
                let selected: Vec<Q3BrowserCacheRow> = saved
                    .rows
                    .iter()
                    .filter(|row| keys.contains(&address_key(&row.address, true)))
                    .cloned()
                    .collect();
                let total = self.lists.get(&source).unwrap().rows.len();
                let count = selected.len().min(total);
                {
                    let list = self.lists.get_mut(&source).unwrap();
                    list.count = count;
                    for position in 0..total {
                        match selected.get(position) {
                            Some(row) => {
                                list.rows[position] = BrowserRow {
                                    address: Some(row.address.clone()),
                                    name: row.name.clone(),
                                    visible: row.visible,
                                    ping: row.ping,
                                };
                            }
                            None => list.rows[position] = empty_row(),
                        }
                    }
                    list.seen.clear();
                    for address in &canonical {
                        list.seen.insert(address_key(address, true));
                    }
                    list.overflow.clear();
                }
            } else {
                let total = self.lists.get(&source).unwrap().rows.len();
                let count = self.lists.get(&source).unwrap().count;
                for position in 0..total {
                    let current = self.lists.get(&source).unwrap().rows[position].clone();
                    let restored = if position < count && current.address.is_some() {
                        let current_address = current.address.clone().expect("checked above");
                        saved
                            .rows
                            .iter()
                            .find(|row| {
                                same_option(&Some(row.address.clone()), &current_address)
                            })
                            .cloned()
                    } else {
                        None
                    };
                    self.lists.get_mut(&source).unwrap().rows[position] = match restored {
                        Some(row) => BrowserRow {
                            address: Some(row.address),
                            name: row.name,
                            visible: row.visible,
                            ping: row.ping,
                        },
                        None => {
                            if position < count {
                                current
                            } else {
                                empty_row()
                            }
                        }
                    };
                }
            }
        }
        Ok(())
    }

    /// `saveServersToCache()` (synchronous).
    pub fn save_servers_to_cache(&mut self) -> Result<(), String> {
        self.entry(self.generation)?;
        let generation = self.generation;
        let mut lists = Vec::new();
        for source in [1i32, 2, 3] {
            if !self.sync_list(source)? {
                continue;
            }
            let list = self.lists.get(&source).unwrap();
            let rows: Vec<Q3BrowserCacheRow> = list.rows[..list.count]
                .iter()
                .filter_map(|row| {
                    row.address.as_ref().map(|address| Q3BrowserCacheRow {
                        address: address.clone(),
                        name: row.name.clone(),
                        visible: row.visible,
                        ping: row.ping,
                    })
                })
                .collect();
            lists.push(Q3BrowserCacheList { source, rows });
        }
        self.host.save_q3_cache(&Q3BrowserCacheView { lists })?;
        self.entry(generation)?;
        Ok(())
    }

    /// `close()`.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.generation += 1;
        for index in 0..self.pings.len() {
            let handle = self.pings[index].handle;
            self.release(handle);
            self.pings[index].handle = None;
            self.pings[index].address = None;
        }
        for index in 0..self.statuses.len() {
            let handle = self.statuses[index].handle;
            self.release(handle);
            self.statuses[index].handle = None;
            self.statuses[index].address = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeHost {
        statuses: HashMap<String, ServerStatusView>,
        lists: HashMap<i32, Q3BrowserListState>,
        results: HashMap<u64, DiscoveryResult>,
        next_handle: u64,
        resolved: HashMap<String, NetworkAddress>,
        cache: Option<Q3BrowserCacheView>,
        removed: Vec<i32>,
        open: bool,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                open: true,
                ..Default::default()
            }
        }
    }

    impl Q3BrowserHost for FakeHost {
        fn entry_status(&self, address: &NetworkAddress) -> Option<ServerStatusView> {
            self.statuses.get(&address_key(address, true)).cloned()
        }
        fn request(&mut self, _address: &NetworkAddress, _now: i64, _kind: &str) -> Option<u64> {
            self.next_handle += 1;
            let handle = self.next_handle;
            self.results
                .entry(handle)
                .or_insert(DiscoveryResult::Pending);
            Some(handle)
        }
        fn request_result(&self, handle: u64) -> Option<DiscoveryResult> {
            self.results.get(&handle).cloned()
        }
        fn release_request(&mut self, handle: u64) {
            self.results.remove(&handle);
        }
        fn q3_list(&self, source: i32) -> Q3BrowserListState {
            self.lists.get(&source).cloned().unwrap_or(Q3BrowserListState {
                addresses: Vec::new(),
                pending: false,
                generation: 0,
                reset_generation: 0,
            })
        }
        fn resolve_q3(&mut self, text: &str) -> Option<NetworkAddress> {
            self.resolved.get(text).cloned()
        }
        fn add_q3(&mut self, _source: i32, _address: &NetworkAddress) {}
        fn remove_q3(&mut self, source: i32, _address: &NetworkAddress) {
            self.removed.push(source);
        }
        fn scan_q3(&mut self) {}
        fn request_q3_master(
            &mut self,
            _source: i32,
            _remote: &str,
            _protocol: i32,
            _keywords: &[String],
        ) -> Result<(), String> {
            Ok(())
        }
        fn load_q3_cache(&mut self) -> Result<Option<Q3BrowserCacheView>, String> {
            Ok(self.cache.clone())
        }
        fn save_q3_cache(&mut self, _view: &Q3BrowserCacheView) -> Result<(), String> {
            Ok(())
        }
        fn assert_open(&self) -> Result<(), String> {
            if self.open {
                Ok(())
            } else {
                Err("closed".to_string())
            }
        }
    }

    fn now() -> i64 {
        1000
    }

    fn max_ping() -> i64 {
        100
    }

    fn resend_after() -> i64 {
        5000
    }

    fn print(_text: &str) {}

    type TestView = Q3BrowserView<
        FakeHost,
        fn() -> i64,
        fn() -> i64,
        fn() -> i64,
        fn(&str),
    >;

    fn make_view(host: FakeHost) -> TestView {
        Q3BrowserView::new(host, now, max_ping, resend_after, print)
    }

    fn address(host: [u8; 4], port: u16) -> NetworkAddress {
        NetworkAddress::Ipv4 { host, port }
    }

    fn status(name: &str, map: &str, players: i32) -> ServerStatusView {
        ServerStatusView {
            challenge: String::new(),
            name: name.to_string(),
            map: map.to_string(),
            players,
            max_players: 8,
            rules: vec![("gametype".to_string(), "0".to_string())],
            player_details: Vec::new(),
            wire_protocol: 68,
        }
    }

    #[test]
    fn counts_and_row_access() {
        let mut host = FakeHost::new();
        host.lists.insert(
            0,
            Q3BrowserListState {
                addresses: vec![address([10, 0, 0, 1], 27960)],
                pending: false,
                generation: 1,
                reset_generation: 0,
            },
        );
        let mut view = make_view(host);
        assert_eq!(view.get_server_count(0).unwrap(), 1);
        assert_eq!(view.get_server_count(9).unwrap(), 0);
        assert_eq!(
            view.get_server_address_string(0, 0, 64, None).unwrap(),
            "10.0.0.1:27960"
        );
        assert_eq!(view.get_server_ping(0, 0).unwrap(), -1);
        assert_eq!(view.get_server_ping(9, 0).unwrap(), -1);
    }

    #[test]
    fn pending_list_reports_minus_one() {
        let mut host = FakeHost::new();
        host.lists.insert(
            1,
            Q3BrowserListState {
                addresses: Vec::new(),
                pending: true,
                generation: 1,
                reset_generation: 0,
            },
        );
        let mut view = make_view(host);
        assert_eq!(view.get_server_count(1).unwrap(), -1);
    }

    #[test]
    fn add_duplicate_and_remove() {
        let target = address([10, 0, 0, 7], 27960);
        let mut host = FakeHost::new();
        host.resolved
            .insert("srv".to_string(), target.clone());
        let mut view = make_view(host);
        assert_eq!(view.add_server(3, || "My Server".to_string(), || "srv".to_string()).unwrap(), 1);
        assert_eq!(view.add_server(3, || "My Server".to_string(), || "srv".to_string()).unwrap(), 0);
        assert_eq!(view.add_server(3, || "X".to_string(), || "unknown".to_string()).unwrap(), -1);
        assert_eq!(view.server_visibility_value(3, 0).unwrap(), 1);
        view.remove_server(3, || "srv".to_string()).unwrap();
        // After removal the slot is gone from the visible rows.
        assert_eq!(view.host.removed, vec![3]);
    }

    #[test]
    fn compare_orders_names_case_insensitively() {
        let mut host = FakeHost::new();
        let first = address([10, 0, 0, 1], 27960);
        let second = address([10, 0, 0, 2], 27960);
        host.statuses
            .insert(address_key(&first, true), status("Bravo", "q3dm1", 1));
        host.statuses
            .insert(address_key(&second, true), status("alpha", "q3dm2", 5));
        host.lists.insert(
            0,
            Q3BrowserListState {
                addresses: vec![first, second],
                pending: false,
                generation: 1,
                reset_generation: 0,
            },
        );
        let mut view = make_view(host);
        // "Bravo" vs "alpha": 'B' vs folded 'a'->'A' => 66 > 65.
        assert_eq!(view.compare_servers(0, 0, 0, 0, 1).unwrap(), 1);
        assert_eq!(view.compare_servers(0, 0, 1, 0, 1).unwrap(), -1);
        // Players key: 1 < 5.
        assert_eq!(view.compare_servers(0, 2, 0, 0, 1).unwrap(), -1);
        assert_eq!(view.compare_servers(9, 0, 0, 0, 1).unwrap(), 0);
    }

    #[test]
    fn visible_rows_start_pings() {
        let target = address([10, 0, 0, 9], 27960);
        let mut host = FakeHost::new();
        host.lists.insert(
            0,
            Q3BrowserListState {
                addresses: vec![target.clone()],
                pending: false,
                generation: 1,
                reset_generation: 0,
            },
        );
        host.statuses.insert(
            address_key(&target, true),
            status("Pingable", "q3dm1", 0),
        );
        let mut view = make_view(host);
        view.mark_server_visible_value(0, -1, 1).unwrap();
        assert!(view.update_visible_pings(0).unwrap());
        assert_eq!(view.get_ping_queue_count().unwrap(), 1);
        view.host.results.insert(
            1,
            DiscoveryResult::Completed {
                status: status("Pingable", "q3dm1", 0),
                ping_milliseconds: 42,
            },
        );
        let (text, time) = view.get_ping(0, 64, None).unwrap();
        assert_eq!(text, "10.0.0.9:27960");
        assert_eq!(time, 43);
    }

    #[test]
    fn status_command_then_read() {
        let target = address([10, 0, 0, 3], 27960);
        let mut host = FakeHost::new();
        host.resolved
            .insert("srv".to_string(), target.clone());
        host.statuses.insert(
            address_key(&target, true),
            status("Stat", "q3dm7", 2),
        );
        let mut view = make_view(host);
        view.server_status_command("srv").unwrap();
        view.host.results.insert(
            1,
            DiscoveryResult::Completed {
                status: status("Stat", "q3dm7", 2),
                ping_milliseconds: 5,
            },
        );
        let value = view.server_status(Some("srv"), Some(8192), None).unwrap();
        assert!(value.is_some());
        assert!(value.unwrap().contains("\\gametype\\0"));
        assert!(view.server_status(None, None, None).unwrap().is_none());
    }

    #[test]
    fn close_blocks_further_access() {
        let mut view = make_view(FakeHost::new());
        view.close();
        assert!(view.get_server_count(0).is_err());
    }
}
