// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod services_admin; in crates/quake-network/src/lib.rs
//! Server administration services.
//! Port of `src/network/services/admin.ts` (`IpFilterList`,
//! `FloodLimiter`, `ConnectionlessGate`, `SourceChatFlood`,
//! `q3RconCommand`, `RconService`) and the `RankingLifecycle`
//! half of `src/network/services/rankings.ts`. The rcon guard
//! stays in `rcon_guard`, addresses in `endpoint`, and the
//! ranking view mapping in `ranking_view`.

use crate::endpoint::{address_key, NetworkAddress};
use crate::ranking_view::{RankingPlayerState, RankingServiceState};
use crate::rcon_guard::{password_matches, RconGuard};

/// `Ipv4Filter`: little-endian mask/compare words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4Filter {
    pub mask: u32,
    pub compare: u32,
}

/// `sourceIpv4Filter`: omitted/zero octets are wildcards.
pub fn source_ipv4_filter(text: &str) -> Option<Ipv4Filter> {
    let bytes = text.as_bytes();
    let mut octets = [0u8; 4];
    let mut masks = [0u8; 4];
    let mut cursor = 0;
    for index in 0..4 {
        let start = cursor;
        while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if start == cursor {
            return None;
        }
        let value: u32 = text[start..cursor].parse().unwrap_or(0) & 255;
        octets[index] = value as u8;
        if value != 0 {
            masks[index] = 255;
        }
        if cursor >= bytes.len() {
            break;
        }
        cursor += 1;
    }
    Some(Ipv4Filter {
        mask: u32::from_le_bytes(masks),
        compare: u32::from_le_bytes(octets),
    })
}

/// `cidrIpv4Filter`.
pub fn cidr_ipv4_filter(host: [u8; 4], prefix_bits: i32) -> Result<Ipv4Filter, String> {
    if !(0..=32).contains(&prefix_bits) {
        return Err("Invalid IPv4 prefix".to_string());
    }
    let mut masks = [0u8; 4];
    for (index, mask) in masks.iter_mut().enumerate() {
        let taken = prefix_bits - index as i32 * 8;
        *mask = if taken >= 8 {
            255
        } else if taken <= 0 {
            0
        } else {
            (255u32 << (8 - taken as u32)) as u8
        };
    }
    let mask = u32::from_le_bytes(masks);
    Ok(Ipv4Filter {
        mask,
        compare: u32::from_le_bytes(host) & mask,
    })
}

/// Filter list mode (`"deny-matches"` / `"allow-matches"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpFilterMode {
    DenyMatches,
    AllowMatches,
}

/// `IpFilterList` (Q2 `addip` semantics).
pub struct IpFilterList {
    mode: IpFilterMode,
    entries: Vec<Ipv4Filter>,
}

impl IpFilterList {
    pub fn new(mode: IpFilterMode) -> Self {
        Self {
            mode,
            entries: Vec::new(),
        }
    }

    pub fn add(&mut self, filter: Ipv4Filter) {
        self.entries.push(filter);
    }

    pub fn remove(&mut self, filter: &Ipv4Filter) -> bool {
        let Some(index) = self.entries.iter().position(|entry| entry == filter) else {
            return false;
        };
        self.entries.remove(index);
        true
    }

    pub fn rejects(&self, address: &NetworkAddress) -> bool {
        let NetworkAddress::Ipv4 { host, .. } = address else {
            return false;
        };
        let value = u32::from_le_bytes(*host);
        let matches = self
            .entries
            .iter()
            .any(|filter| value & filter.mask == filter.compare);
        match self.mode {
            IpFilterMode::DenyMatches => matches,
            IpFilterMode::AllowMatches => !matches,
        }
    }

    pub fn snapshot(&self) -> Vec<Ipv4Filter> {
        self.entries.clone()
    }
}

/// `FloodLimiter`: per-source token bucket with oldest-partial
/// expiry when the bounded table fills.
pub struct FloodLimiter {
    burst: f64,
    interval_milliseconds: f64,
    max_entries: usize,
    slots: Vec<Option<(String, f64, f64)>>,
}

impl FloodLimiter {
    pub fn new(burst: f64, interval_milliseconds: f64) -> Result<Self, String> {
        Self::with_capacity(burst, interval_milliseconds, 8192)
    }

    pub fn with_capacity(
        burst: f64,
        interval_milliseconds: f64,
        max_entries: usize,
    ) -> Result<Self, String> {
        if burst <= 0.0 || interval_milliseconds <= 0.0 || max_entries < 1 {
            return Err("Invalid flood limit".to_string());
        }
        Ok(Self {
            burst,
            interval_milliseconds,
            max_entries,
            slots: vec![None; max_entries],
        })
    }

    fn slot(&self, key: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|(entry, _, _)| entry == key))
    }

    fn claim(&mut self, key: &str) -> Option<usize> {
        if let Some(index) = self.slot(key) {
            return Some(index);
        }
        self.slots.iter().position(|slot| slot.is_none())
    }

    pub fn allow(&mut self, address: &NetworkAddress, now: f64) -> bool {
        let key = address_key(address, true);
        if self.slot(&key).is_none() {
            if self.slots.iter().filter(|slot| slot.is_some()).count() >= self.max_entries {
                self.expire(now);
            }
            let Some(index) = self.claim(&key) else {
                return false;
            };
            self.slots[index] = Some((key.clone(), self.burst, now));
        }
        let index = self.slot(&key).expect("flood slot claimed");
        let (key, tokens, time) = self.slots[index].as_ref().unwrap().clone();
        let refilled =
            (tokens + (now - time).max(0.0) / self.interval_milliseconds).min(self.burst);
        let allowed = refilled >= 1.0;
        self.slots[index] = Some((key, if allowed { refilled - 1.0 } else { refilled }, now));
        allowed
    }

    fn expire(&mut self, now: f64) {
        let span = self.burst * self.interval_milliseconds;
        for slot in self.slots.iter_mut() {
            if let Some((_, _, time)) = slot {
                if now - *time > span {
                    *slot = None;
                }
            }
        }
    }
}

/// `ConnectionlessGate`: unauthenticated reply budgets.
pub struct ConnectionlessGate {
    per_source: FloodLimiter,
    global: FloodLimiter,
}

impl ConnectionlessGate {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            per_source: FloodLimiter::new(10.0, 200.0)?,
            global: FloodLimiter::with_capacity(400.0, 5.0, 1)?,
        })
    }

    pub fn allow(&mut self, address: &NetworkAddress, now: f64) -> bool {
        if matches!(address, NetworkAddress::Loopback { .. }) {
            return true;
        }
        let everyone = NetworkAddress::Ipv4 {
            host: [0, 0, 0, 0],
            port: 0,
        };
        self.per_source.allow(address, now) && self.global.allow(&everyone, now)
    }
}

impl Default for ConnectionlessGate {
    fn default() -> Self {
        Self::new().expect("connectionless gate defaults are valid")
    }
}

/// `SourceChatFlood` check outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatCheck {
    Allowed,
    Locked { seconds: f64 },
    Flood { seconds: f64 },
}

/// `SourceChatFlood`: ten-entry ring, realtime seconds.
pub struct SourceChatFlood {
    messages: usize,
    seconds: f64,
    lock_seconds: f64,
    times: [f64; 10],
    head: usize,
    locked_until: f64,
}

impl SourceChatFlood {
    pub fn new(messages: usize, seconds: f64, lock_seconds: f64) -> Result<Self, String> {
        if messages > 10 || seconds < 0.0 || lock_seconds < 0.0 {
            return Err("Invalid source chat flood policy".to_string());
        }
        Ok(Self {
            messages,
            seconds,
            lock_seconds,
            times: [0.0; 10],
            head: 0,
            locked_until: 0.0,
        })
    }

    pub fn check(&mut self, now: f64, paused: bool) -> ChatCheck {
        if self.messages == 0 {
            return ChatCheck::Allowed;
        }
        if !paused && now < self.locked_until {
            return ChatCheck::Locked {
                seconds: (self.locked_until - now).trunc(),
            };
        }
        // TS: (head - messages + 11) % 10
        let previous = self.times[(self.head + 11 - self.messages) % 10];
        if !paused && previous != 0.0 && now - previous < self.seconds {
            self.locked_until = now + self.lock_seconds;
            return ChatCheck::Flood {
                seconds: self.lock_seconds.trunc(),
            };
        }
        self.head = (self.head + 1) % 10;
        self.times[self.head] = now;
        ChatCheck::Allowed
    }
}

/// `q3RconCommand`: advance past `rcon <password>` without
/// retokenizing command quotes.
pub fn q3_rcon_command(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut cursor = 4.min(bytes.len());
    while cursor < bytes.len() && bytes[cursor] == b' ' {
        cursor += 1;
    }
    while cursor < bytes.len() && bytes[cursor] != b' ' {
        cursor += 1;
    }
    while cursor < bytes.len() && bytes[cursor] == b' ' {
        cursor += 1;
    }
    let mut start = cursor;
    while start < bytes.len() && !line.is_char_boundary(start) {
        start += 1;
    }
    let mut end = (start + 1023).min(bytes.len());
    while end > start && !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[start..end]
}

/// `RconResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RconResult {
    Throttled,
    Disabled,
    Denied,
    Executed,
}

/// `RconHost` (sync form).
pub trait RconHost {
    fn password(&self) -> &str;
    fn execute(&self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String>;
    fn reply(&self, to: &NetworkAddress, text: &str);
}

/// Rcon profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RconProfile {
    Q3,
    Unified,
}

/// `RconService`: 500 ms per-source slot, serial execution.
/// Synchronous here, so the TS promise `tail` is just inline
/// order; overflowed output flushes at `output_bytes - 1`.
pub struct RconService {
    slots: Vec<Option<(String, u32)>>,
    guard: RconGuard,
    profile: RconProfile,
    output_bytes: usize,
}

impl RconService {
    pub fn new(profile: RconProfile, output_bytes: usize) -> Result<Self, String> {
        if output_bytes < 5 {
            return Err(
                "Rcon output buffer must hold a complete character and terminator".to_string(),
            );
        }
        Ok(Self {
            slots: vec![None; 1024],
            guard: RconGuard::new(3, 1024),
            profile,
            output_bytes,
        })
    }

    fn slot(&self, key: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|(entry, _)| entry == key))
    }

    pub fn handle(
        &mut self,
        host: &dyn RconHost,
        from: &NetworkAddress,
        supplied_password: &str,
        command: &str,
        milliseconds: f64,
    ) -> Result<RconResult, String> {
        let source = address_key(from, false);
        let time = milliseconds as u32;
        let known = self.slot(&source);
        let last = known
            .map(|index| self.slots[index].as_ref().unwrap().1)
            .unwrap_or(0);
        let next = last.wrapping_add(500);
        if known.is_some_and(|_| time < next) || !self.guard.permitted(&source, milliseconds) {
            return Ok(RconResult::Throttled);
        }
        let index = match known {
            Some(index) => index,
            None => {
                if self.slots.iter().filter(|slot| slot.is_some()).count() >= self.slots.len() {
                    self.slots.fill(None);
                }
                match self.slots.iter().position(|slot| slot.is_none()) {
                    Some(index) => index,
                    None => return Ok(RconResult::Throttled),
                }
            }
        };
        self.slots[index] = Some((source.clone(), time));
        let password = host.password();
        if password.is_empty() {
            host.reply(from, "No rconpassword set on the server.\n");
            return Ok(RconResult::Disabled);
        }
        if !password_matches(password, supplied_password) {
            self.guard.failed(&source, milliseconds);
            host.reply(from, "Bad rconpassword.\n");
            return Ok(RconResult::Denied);
        }
        self.guard.succeeded(&source);
        let mut buffered = String::new();
        let mut output_error: Option<String> = None;
        let profile = self.profile;
        let output_bytes = self.output_bytes;
        let mut output = |part: &str| {
            for character in part.chars() {
                if profile == RconProfile::Q3 && character as u32 > 255 {
                    output_error = Some("Source rcon output requires byte characters".to_string());
                    return;
                }
                // TS measures the candidate per profile: Q3 sizes in
                // UTF-16 code units (`candidate.length`), unified in
                // UTF-8 bytes (`TextEncoder`). ASCII is identical under
                // both; non-ASCII flushes at the TS boundary here too.
                let candidate_len = if profile == RconProfile::Q3 {
                    buffered.chars().count() + 1
                } else {
                    buffered.len() + character.len_utf8()
                };
                if candidate_len > output_bytes - 1 {
                    if !buffered.is_empty() {
                        host.reply(from, &buffered);
                        buffered.clear();
                    }
                }
                buffered.push(character);
            }
        };
        let text = if profile == RconProfile::Q3 {
            command.chars().take(1023).collect::<String>()
        } else {
            command.to_string()
        };
        let result = if text.is_empty() {
            Ok(())
        } else {
            host.execute(&text, &mut output)
        };
        if !buffered.is_empty() {
            host.reply(from, &buffered);
            buffered.clear();
        }
        result?;
        if let Some(error) = output_error {
            return Err(error);
        }
        Ok(RconResult::Executed)
    }
}

// --- `services/rankings.ts` -------------------------------------------------

/// `RankingAccount`.
#[derive(Clone, Debug, PartialEq)]
pub struct RankingAccount {
    pub player_id: u64,
    pub rank: f64,
}

/// `RankingMatch`.
#[derive(Clone, Debug, PartialEq)]
pub struct RankingMatch {
    pub game_id: u64,
}

/// `RankingAccountRequest`.
#[derive(Clone, Debug, PartialEq)]
pub enum RankingAccountRequest {
    Login {
        username: String,
        password: String,
    },
    Create {
        username: String,
        password: String,
        email: String,
    },
}

/// `RankingLoginResult`.
#[derive(Clone, Debug, PartialEq)]
pub enum RankingLoginResult {
    Active(RankingAccount),
    Denied { reason: String },
}

/// `RankingServiceReport`.
#[derive(Clone, Debug, PartialEq)]
pub enum RankingServiceReport {
    Integer {
        self_id: u64,
        other_id: u64,
        key: i64,
        value: i64,
        accumulate: bool,
    },
    Text {
        self_id: u64,
        other_id: u64,
        key: i64,
        value: String,
    },
}

/// `RankingServiceProvider` (sync form).
pub trait RankingServiceProvider {
    fn endpoint(&self) -> String;
    fn begin(&mut self, game_key: &str) -> Result<RankingMatch, String>;
    fn login(
        &mut self,
        m: &RankingMatch,
        request: &RankingAccountRequest,
    ) -> Result<RankingLoginResult, String>;
    fn join(&mut self, m: &RankingMatch, account: &RankingAccount) -> Result<(), String>;
    fn report(&mut self, m: &RankingMatch, report: &RankingServiceReport) -> Result<(), String>;
    fn poll(&mut self) -> Result<(), String>;
    fn logout(&mut self, m: &RankingMatch, account: &RankingAccount) -> Result<(), String>;
    fn finish(&mut self, m: &RankingMatch) -> Result<(), String>;
}

/// `RankingLifecycle`: serialized match/player machine over an
/// optional provider. Synchronous, so the TS promise tail is
/// inline order; provider errors move the service to
/// `Unavailable` exactly like the TS `enqueue` catch.
pub struct RankingLifecycle {
    provider: Option<Box<dyn RankingServiceProvider + Send>>,
    current: RankingServiceState,
    m: Option<RankingMatch>,
    players: Vec<(i32, RankingPlayerState)>,
    changed: Box<dyn FnMut(i32, RankingPlayerState)>,
    service_changed: Box<dyn FnMut(RankingServiceState)>,
}

impl RankingLifecycle {
    pub fn new(
        provider: Option<Box<dyn RankingServiceProvider + Send>>,
        changed: impl FnMut(i32, RankingPlayerState) + 'static,
        service_changed: impl FnMut(RankingServiceState) + 'static,
    ) -> Self {
        Self {
            provider,
            current: RankingServiceState::Disabled,
            m: None,
            players: Vec::new(),
            changed: Box::new(changed),
            service_changed: Box::new(service_changed),
        }
    }

    fn set_state(&mut self, state: RankingServiceState) {
        self.current = state.clone();
        (self.service_changed)(state);
    }

    fn unavailable(&mut self, reason: String) {
        self.set_state(RankingServiceState::Unavailable { reason });
    }

    pub fn state(&self) -> RankingServiceState {
        self.current.clone()
    }

    pub fn player(&self, slot: i32) -> RankingPlayerState {
        self.players
            .iter()
            .find(|(entry, _)| *entry == slot)
            .map(|(_, state)| state.clone())
            .unwrap_or(RankingPlayerState::New)
    }

    fn set_player(&mut self, slot: i32, state: RankingPlayerState) {
        match self.players.iter_mut().find(|(entry, _)| *entry == slot) {
            Some(entry) => entry.1 = state.clone(),
            None => self.players.push((slot, state.clone())),
        }
        (self.changed)(slot, state);
    }

    fn active_id(&self, slot: i32) -> Option<u64> {
        if slot == -1 {
            return Some(0);
        }
        match self.player(slot) {
            RankingPlayerState::Active { player_id, .. } => Some(player_id),
            _ => None,
        }
    }

    pub fn begin(
        &mut self,
        enabled: bool,
        single_player: bool,
        game_key: &str,
    ) -> Result<(), String> {
        if self.m.is_some() {
            return Err("Ranking match is already active".to_string());
        }
        if !enabled || single_player {
            self.set_state(RankingServiceState::Disabled);
            return Ok(());
        }
        if self.provider.is_none() {
            self.unavailable(
                "No ranking service is configured. Local progress and match records remain available."
                    .to_string(),
            );
            return Ok(());
        }
        self.set_state(RankingServiceState::Starting);
        let begin_result = self
            .provider
            .as_mut()
            .expect("provider checked above")
            .begin(game_key);
        match begin_result {
            Ok(m) => {
                let game_id = m.game_id;
                self.m = Some(m);
                self.set_state(RankingServiceState::Active { game_id });
                Ok(())
            }
            Err(error) => {
                self.unavailable(error.clone());
                Err(error)
            }
        }
    }

    pub fn account(&mut self, slot: i32, request: RankingAccountRequest) -> Result<(), String> {
        if self.provider.is_none()
            || self.m.is_none()
            || !matches!(self.current, RankingServiceState::Active { .. })
        {
            return Err("Ranking service is not active".to_string());
        }
        if matches!(self.player(slot), RankingPlayerState::Active { .. }) {
            return Err("Ranking player is already active".to_string());
        }
        self.set_player(slot, RankingPlayerState::Pending);
        let m = self.m.clone().expect("match checked");
        let result = {
            let provider = self.provider.as_mut().expect("provider checked");
            provider.login(&m, &request)
        };
        let account = match result {
            Err(error) => {
                self.set_player(
                    slot,
                    RankingPlayerState::Denied {
                        reason: error.clone(),
                    },
                );
                return Err(error);
            }
            Ok(RankingLoginResult::Denied { reason }) => {
                self.set_player(slot, RankingPlayerState::Denied { reason });
                return Ok(());
            }
            Ok(RankingLoginResult::Active(account)) => account,
        };
        for (_, state) in &self.players {
            if let RankingPlayerState::Active { player_id, .. } = state {
                if *player_id == account.player_id {
                    let reason = "Ranking account is already joined".to_string();
                    self.set_player(
                        slot,
                        RankingPlayerState::Denied {
                            reason: reason.clone(),
                        },
                    );
                    return Err(reason);
                }
            }
        }
        let provider = self.provider.as_mut().expect("provider checked");
        if let Err(error) = provider.join(&m, &account) {
            self.set_player(
                slot,
                RankingPlayerState::Denied {
                    reason: error.clone(),
                },
            );
            return Err(error);
        }
        self.set_player(
            slot,
            RankingPlayerState::Active {
                player_id: account.player_id,
                rank: account.rank,
            },
        );
        Ok(())
    }

    pub fn report_int(
        &mut self,
        self_slot: i32,
        other_slot: i32,
        key: i64,
        value: i64,
        accumulate: bool,
    ) -> Result<(), String> {
        self.report(self_slot, other_slot, |first, second| {
            RankingServiceReport::Integer {
                self_id: first,
                other_id: second,
                key,
                value,
                accumulate,
            }
        })
    }

    pub fn report_text(
        &mut self,
        self_slot: i32,
        other_slot: i32,
        key: i64,
        value: String,
    ) -> Result<(), String> {
        self.report(self_slot, other_slot, |first, second| {
            RankingServiceReport::Text {
                self_id: first,
                other_id: second,
                key,
                value,
            }
        })
    }

    fn report(
        &mut self,
        self_slot: i32,
        other_slot: i32,
        make: impl FnOnce(u64, u64) -> RankingServiceReport,
    ) -> Result<(), String> {
        if !matches!(self.current, RankingServiceState::Active { .. })
            || self.m.is_none()
            || self.provider.is_none()
        {
            return Ok(());
        }
        let (Some(first), Some(second)) = (self.active_id(self_slot), self.active_id(other_slot))
        else {
            return Ok(());
        };
        let m = self.m.clone().expect("match checked");
        let provider = self.provider.as_mut().expect("provider checked");
        provider.report(&m, &make(first, second))
    }

    pub fn frame(&mut self) -> Result<(), String> {
        if matches!(self.current, RankingServiceState::Active { .. }) {
            if let Some(provider) = self.provider.as_mut() {
                return provider.poll();
            }
        }
        Ok(())
    }

    pub fn reset(&mut self, slot: i32) {
        if matches!(self.current, RankingServiceState::Active { .. }) {
            match self.player(slot) {
                RankingPlayerState::Denied { .. } | RankingPlayerState::Spectator => {
                    self.set_player(slot, RankingPlayerState::New);
                }
                _ => {}
            }
        }
    }

    pub fn spectate(&mut self, slot: i32) -> Result<(), String> {
        if !matches!(self.current, RankingServiceState::Active { .. }) {
            return Ok(());
        }
        if let RankingPlayerState::Active { player_id, rank } = self.player(slot) {
            if let (Some(m), Some(provider)) = (self.m.clone(), self.provider.as_mut()) {
                provider.logout(&m, &RankingAccount { player_id, rank })?;
            }
        }
        self.set_player(slot, RankingPlayerState::Spectator);
        Ok(())
    }

    pub fn disconnect(&mut self, slot: i32) -> Result<(), String> {
        let player = self.player(slot);
        let result = if let (RankingPlayerState::Active { player_id, rank }, Some(m)) =
            (player, self.m.clone())
        {
            if let Some(provider) = self.provider.as_mut() {
                provider.logout(&m, &RankingAccount { player_id, rank })
            } else {
                Ok(())
            }
        } else {
            Ok(())
        };
        self.players.retain(|(entry, _)| *entry != slot);
        (self.changed)(slot, RankingPlayerState::New);
        result
    }

    pub fn end(&mut self) -> Result<(), String> {
        let Some(m) = self.m.clone() else {
            return Ok(());
        };
        self.set_state(RankingServiceState::Ending);
        let mut failures: Vec<String> = Vec::new();
        let slots: Vec<(i32, RankingPlayerState)> = self.players.clone();
        for (slot, player) in slots {
            if let RankingPlayerState::Active { player_id, rank } = player {
                if let Some(provider) = self.provider.as_mut() {
                    if let Err(error) = provider.logout(&m, &RankingAccount { player_id, rank }) {
                        failures.push(error);
                    }
                }
            }
            (self.changed)(slot, RankingPlayerState::New);
        }
        if let Some(provider) = self.provider.as_mut() {
            if let Err(error) = provider.finish(&m) {
                failures.push(error);
            }
        }
        self.m = None;
        self.players.clear();
        self.set_state(RankingServiceState::Disabled);
        if failures.is_empty() {
            Ok(())
        } else {
            Err("Ranking report submission or cleanup failed".to_string())
        }
    }
}

#[cfg(test)]
mod services_admin_tests {
    use super::*;

    fn ipv4(a: u8, b: u8, c: u8, d: u8) -> NetworkAddress {
        NetworkAddress::Ipv4 {
            host: [a, b, c, d],
            port: 27910,
        }
    }

    #[test]
    fn source_filter_wildcards() {
        let filter = source_ipv4_filter("10.0.0.1").unwrap();
        assert_eq!(filter.mask, u32::from_le_bytes([255, 0, 0, 255]));
        assert_eq!(filter.compare, u32::from_le_bytes([10, 0, 0, 1]));
        let mut list = IpFilterList::new(IpFilterMode::DenyMatches);
        list.add(filter);
        assert!(list.rejects(&ipv4(10, 7, 8, 1)));
        assert!(!list.rejects(&ipv4(10, 7, 8, 2)));
        assert!(!list.rejects(&NetworkAddress::Loopback {
            id: "local".to_string()
        }));
        assert!(list.remove(&filter));
        assert!(!list.remove(&filter));
        assert!(source_ipv4_filter("10..1").is_none());
        let any = source_ipv4_filter("0").unwrap();
        assert_eq!(any.mask, 0);
        let cidr = cidr_ipv4_filter([192, 168, 1, 77], 24).unwrap();
        assert_eq!(cidr.compare, u32::from_le_bytes([192, 168, 1, 0]));
        assert!(cidr_ipv4_filter([1, 2, 3, 4], 33).is_err());
        let allow = IpFilterList::new(IpFilterMode::AllowMatches);
        assert!(allow.rejects(&ipv4(1, 2, 3, 4)));
    }

    #[test]
    fn flood_buckets() {
        let mut limiter = FloodLimiter::new(2.0, 1000.0).unwrap();
        let from = ipv4(1, 2, 3, 4);
        assert!(limiter.allow(&from, 0.0));
        assert!(limiter.allow(&from, 1.0));
        assert!(!limiter.allow(&from, 2.0));
        assert!(limiter.allow(&from, 1001.0));
        let mut gate = ConnectionlessGate::new().unwrap();
        let loopback = NetworkAddress::Loopback {
            id: "local".to_string(),
        };
        assert!(gate.allow(&loopback, 0.0));
        assert!(FloodLimiter::new(0.0, 1.0).is_err());
    }

    #[test]
    fn chat_flood_locks() {
        let mut flood = SourceChatFlood::new(3, 10.0, 30.0).unwrap();
        assert_eq!(flood.check(1.0, false), ChatCheck::Allowed);
        assert_eq!(flood.check(2.0, false), ChatCheck::Allowed);
        assert_eq!(flood.check(3.0, false), ChatCheck::Allowed);
        assert!(matches!(
            flood.check(4.0, false),
            ChatCheck::Flood { seconds: 30.0 }
        ));
        assert!(matches!(flood.check(5.0, false), ChatCheck::Locked { .. }));
        assert_eq!(flood.check(100.0, false), ChatCheck::Allowed);
        assert_eq!(q3_rcon_command("rcon secret sv_cheats 1"), "sv_cheats 1");
    }

    #[test]
    fn rcon_throttle_and_password() {
        struct Host {
            replies: std::sync::Mutex<Vec<String>>,
        }
        impl RconHost for Host {
            fn password(&self) -> &str {
                "pw"
            }
            fn execute(&self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String> {
                assert!(command.starts_with("status"));
                output("ok\n");
                Ok(())
            }
            fn reply(&self, _to: &NetworkAddress, text: &str) {
                self.replies.lock().unwrap().push(text.to_string());
            }
        }
        let host = Host {
            replies: std::sync::Mutex::new(Vec::new()),
        };
        let mut service = RconService::new(RconProfile::Q3, 1008).unwrap();
        let from = ipv4(127, 0, 0, 1);
        // First attempt denied, second within 500 ms throttled.
        assert_eq!(
            service.handle(&host, &from, "bad", "status", 0.0).unwrap(),
            RconResult::Denied
        );
        assert_eq!(
            service.handle(&host, &from, "pw", "status", 100.0).unwrap(),
            RconResult::Throttled
        );
        // Past the slot the command executes.
        assert_eq!(
            service.handle(&host, &from, "pw", "status", 600.0).unwrap(),
            RconResult::Executed
        );
        let replies = host.replies.lock().unwrap();
        assert_eq!(replies[0], "Bad rconpassword.\n");
        assert!(replies[1].contains("ok\n"));
        assert!(RconService::new(RconProfile::Q3, 4).is_err());
    }

    struct MockProvider {
        reports: Vec<RankingServiceReport>,
        logouts: usize,
        finishes: usize,
    }

    impl RankingServiceProvider for MockProvider {
        fn endpoint(&self) -> String {
            "https://rankings.example.test".to_string()
        }
        fn begin(&mut self, _game_key: &str) -> Result<RankingMatch, String> {
            Ok(RankingMatch { game_id: 42 })
        }
        fn login(
            &mut self,
            _m: &RankingMatch,
            request: &RankingAccountRequest,
        ) -> Result<RankingLoginResult, String> {
            match request {
                RankingAccountRequest::Login { username, .. } if username == "al" => {
                    Ok(RankingLoginResult::Active(RankingAccount {
                        player_id: 7,
                        rank: 1.5,
                    }))
                }
                _ => Ok(RankingLoginResult::Denied {
                    reason: "nope".to_string(),
                }),
            }
        }
        fn join(&mut self, _m: &RankingMatch, _account: &RankingAccount) -> Result<(), String> {
            Ok(())
        }
        fn report(
            &mut self,
            _m: &RankingMatch,
            report: &RankingServiceReport,
        ) -> Result<(), String> {
            self.reports.push(report.clone());
            Ok(())
        }
        fn poll(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn logout(&mut self, _m: &RankingMatch, _account: &RankingAccount) -> Result<(), String> {
            self.logouts += 1;
            Ok(())
        }
        fn finish(&mut self, _m: &RankingMatch) -> Result<(), String> {
            self.finishes += 1;
            Ok(())
        }
    }

    #[test]
    fn ranking_lifecycle_flow() {
        let mut lifecycle = RankingLifecycle::new(
            Some(Box::new(MockProvider {
                reports: Vec::new(),
                logouts: 0,
                finishes: 0,
            })),
            |_, _| {},
            |_| {},
        );
        // No-provider style begin rules still hold when disabled.
        lifecycle.begin(false, false, "baseq3").unwrap();
        assert_eq!(lifecycle.state(), RankingServiceState::Disabled);
        lifecycle.begin(true, false, "baseq3").unwrap();
        assert_eq!(
            lifecycle.state(),
            RankingServiceState::Active { game_id: 42 }
        );
        assert!(lifecycle.begin(true, false, "baseq3").is_err());
        lifecycle
            .account(
                0,
                RankingAccountRequest::Login {
                    username: "al".to_string(),
                    password: "x".to_string(),
                },
            )
            .unwrap();
        assert!(matches!(
            lifecycle.player(0),
            RankingPlayerState::Active { player_id: 7, .. }
        ));
        lifecycle.report_int(0, -1, 3, 5, true).unwrap();
        lifecycle.report_text(0, -1, 4, "ok".to_string()).unwrap();
        lifecycle.frame().unwrap();
        assert!(lifecycle
            .account(
                0,
                RankingAccountRequest::Create {
                    username: "bo".to_string(),
                    password: "x".to_string(),
                    email: "e".to_string()
                }
            )
            .is_err());
        lifecycle.spectate(0).unwrap();
        assert_eq!(lifecycle.player(0), RankingPlayerState::Spectator);
        lifecycle.reset(0);
        assert_eq!(lifecycle.player(0), RankingPlayerState::New);
        lifecycle
            .account(
                1,
                RankingAccountRequest::Login {
                    username: "zzz".to_string(),
                    password: "x".to_string(),
                },
            )
            .unwrap();
        assert!(matches!(
            lifecycle.player(1),
            RankingPlayerState::Denied { .. }
        ));
        lifecycle.disconnect(1).unwrap();
        assert_eq!(lifecycle.player(1), RankingPlayerState::New);
        lifecycle.end().unwrap();
        assert_eq!(lifecycle.state(), RankingServiceState::Disabled);
    }

    #[test]
    fn ranking_unavailable_without_provider() {
        let mut lifecycle = RankingLifecycle::new(None, |_, _| {}, |_| {});
        lifecycle.begin(true, false, "baseq3").unwrap();
        assert!(matches!(
            lifecycle.state(),
            RankingServiceState::Unavailable { .. }
        ));
        assert!(lifecycle
            .account(
                0,
                RankingAccountRequest::Login {
                    username: "a".to_string(),
                    password: "b".to_string()
                }
            )
            .is_err());
        assert!(lifecycle.report_int(0, 1, 1, 1, false).is_ok());
        lifecycle.end().unwrap();
    }
}
