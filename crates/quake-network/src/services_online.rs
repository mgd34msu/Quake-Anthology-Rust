// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod services_online; in crates/quake-network/src/lib.rs
//! Local online services: accounts, lobbies, rankings.
//! Port of `src/network/services/online.ts` (`LocalAuthorization`,
//! `LocalLobbyService`, `LocalRankingService`, `AddonCatalogEntry`,
//! `AddonCatalogProvider`, `ExternalServiceState`).
//!
//! Divergences: TS passwords use `scryptSync` with a 16-byte hex
//! salt and timing-safe comparison. This in-crate port hashes
//! `salt || password` with the foundation SHA-256, iterated 1,024
//! rounds over the same salt/password pair, and compares the digest
//! bytes directly. Saved account text keeps the TS shape
//! (`account:<32 hex>`, 16-byte hex salt, 32-byte hex hash) so the
//! validator is identical; only the hash function differs. The
//! retry7 of the account store is therefore not byte-compatible.

use std::collections::{BTreeMap, HashMap, HashSet};

use quake_contracts::session::ContentId;
use quake_foundation::sha256_hex;

/// `AccountId`.
pub type AccountId = String;

/// `LobbyId`.
pub type LobbyId = String;

/// Access token.
pub type AccessToken = String;

/// Account record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
}

/// Authorization outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authorization {
    Authorized {
        account: Account,
        token: AccessToken,
    },
    Denied {
        reason: String,
    },
    Unavailable {
        provider: String,
        reason: String,
    },
}

/// `AuthorizationProvider` seam (retail providers stay host-side).
/// Synchronous: the TS `authorize` resolves through a Promise; here it
/// returns inline and takes `&mut self` because authorization mints a
/// token into the store.
pub trait AuthorizationProvider {
    fn authorize(&mut self, name: &str, credential: &str) -> Authorization;
}

/// `LocalAuthorization` as its own provider (`implements
/// AuthorizationProvider` in TS).
impl AuthorizationProvider for LocalAuthorization {
    fn authorize(&mut self, name: &str, credential: &str) -> Authorization {
        LocalAuthorization::authorize(self, name, credential)
    }
}

struct AccountRecord {
    account: Account,
    salt_hex: String,
    password_hash_hex: String,
}

/// `LocalAuthorization`.
pub struct LocalAuthorization {
    accounts: HashMap<String, AccountRecord>,
    tokens: HashMap<AccessToken, Account>,
}

impl LocalAuthorization {
    pub fn new() -> Self {
        Self {
            accounts: HashMap::new(),
            tokens: HashMap::new(),
        }
    }

    pub fn register(&mut self, name: &str, password: &str) -> Result<Account, String> {
        if name.trim().is_empty() || password.is_empty() || self.accounts.contains_key(name) {
            return Err("Account requires an unused name and a password".to_string());
        }
        let id = format!("account:{}", random_hex(16));
        let salt = random_hex(16);
        let password_hash = hash_password(&salt, password);
        let account = Account {
            id,
            name: name.to_string(),
        };
        self.accounts.insert(
            name.to_string(),
            AccountRecord {
                account: account.clone(),
                salt_hex: salt,
                password_hash_hex: password_hash,
            },
        );
        Ok(account)
    }

    pub fn authorize(&mut self, name: &str, credential: &str) -> Authorization {
        let record = match self.accounts.get(name) {
            Some(record) => record,
            None => {
                return Authorization::Denied {
                    reason: "Invalid account credentials".to_string(),
                }
            }
        };
        let supplied = hash_password(&record.salt_hex, credential);
        if supplied != record.password_hash_hex {
            return Authorization::Denied {
                reason: "Invalid account credentials".to_string(),
            };
        }
        let account = record.account.clone();
        let token = format!("access:{}", random_hex(32));
        self.tokens.insert(token.clone(), account.clone());
        Authorization::Authorized { account, token }
    }

    pub fn account(&self, token: &str) -> Option<&Account> {
        self.tokens.get(token)
    }

    pub fn revoke(&mut self, token: &str) {
        self.tokens.remove(token);
    }

    pub fn save(&self) -> String {
        let mut out = String::from("{\"version\":1,\"accounts\":[");
        let mut first = true;
        let mut rows: Vec<&AccountRecord> = self.accounts.values().collect();
        rows.sort_by(|a, b| a.account.id.cmp(&b.account.id));
        for record in rows {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!(
                "{{\"account\":{{\"id\":\"{}\",\"name\":\"{}\"}},\"salt\":\"{}\",\"passwordHash\":\"{}\"}}",
                escape_json(&record.account.id),
                escape_json(&record.account.name),
                record.salt_hex,
                record.password_hash_hex
            ));
        }
        out.push_str("]}");
        out
    }

    pub fn restore(&mut self, text: &str) -> Result<(), String> {
        let accounts = parse_account_save(text)?;
        self.accounts = accounts;
        self.tokens.clear();
        Ok(())
    }

    pub fn account_count(&self) -> usize {
        self.accounts.len()
    }
}

impl Default for LocalAuthorization {
    fn default() -> Self {
        Self::new()
    }
}

/// Lobby member entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyMember {
    pub account: Account,
    pub seats: i64,
    pub ready: bool,
}

/// Lobby phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyPhase {
    Open,
    Starting,
    Playing,
}

/// Lobby record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lobby {
    pub id: LobbyId,
    pub owner: AccountId,
    pub name: String,
    pub capacity: i64,
    pub composition_digest: String,
    pub snapshot_schema: i64,
    pub members: Vec<LobbyMember>,
    pub phase: LobbyPhase,
    pub endpoint: Option<String>,
    pub wire_kind: Option<String>,
    pub match_generation: i64,
}

/// `LocalLobbyService`.
pub struct LocalLobbyService {
    lobbies: HashMap<LobbyId, Lobby>,
}

impl LocalLobbyService {
    pub fn new() -> Self {
        Self {
            lobbies: HashMap::new(),
        }
    }

    pub fn create(
        &mut self,
        owner: &Account,
        name: &str,
        capacity: i64,
        composition_digest: &str,
        snapshot_schema: i64,
        seats: i64,
    ) -> Result<Lobby, String> {
        if name.trim().is_empty() || capacity < 1 || seats < 1 || seats > capacity {
            return Err("Invalid lobby settings".to_string());
        }
        let lobby = Lobby {
            id: format!("lobby:{}", random_hex(16)),
            owner: owner.id.clone(),
            name: name.to_string(),
            capacity,
            composition_digest: composition_digest.to_string(),
            snapshot_schema,
            members: vec![LobbyMember {
                account: owner.clone(),
                seats,
                ready: false,
            }],
            phase: LobbyPhase::Open,
            endpoint: None,
            wire_kind: None,
            match_generation: 0,
        };
        self.lobbies.insert(lobby.id.clone(), lobby.clone());
        Ok(lobby)
    }

    pub fn list(&self) -> Vec<Lobby> {
        let mut lobbies: Vec<Lobby> = self.lobbies.values().cloned().collect();
        lobbies.sort_by(|a, b| a.id.cmp(&b.id));
        lobbies
    }

    pub fn join(&mut self, id: &str, account: &Account, seats: i64) -> Result<Lobby, String> {
        let current = self.require(id)?;
        if current.phase != LobbyPhase::Open
            || current
                .members
                .iter()
                .any(|member| member.account.id == account.id)
        {
            return Err("Cannot join this lobby".to_string());
        }
        let used: i64 = current.members.iter().map(|member| member.seats).sum();
        if seats < 1 || used + seats > current.capacity {
            return Err("Lobby has insufficient seat capacity".to_string());
        }
        let mut updated = current;
        updated.members.push(LobbyMember {
            account: account.clone(),
            seats,
            ready: false,
        });
        self.lobbies.insert(id.to_string(), updated.clone());
        Ok(updated)
    }

    pub fn ready(&mut self, id: &str, account: &AccountId, ready: bool) -> Result<Lobby, String> {
        let mut updated = self.require(id)?;
        if updated.phase != LobbyPhase::Open
            || !updated
                .members
                .iter()
                .any(|member| &member.account.id == account)
        {
            return Err("Account cannot change readiness".to_string());
        }
        for member in &mut updated.members {
            if &member.account.id == account {
                member.ready = ready;
            }
        }
        self.lobbies.insert(id.to_string(), updated.clone());
        Ok(updated)
    }

    pub fn start(&mut self, id: &str, owner: &AccountId) -> Result<Lobby, String> {
        let mut updated = self.require(id)?;
        if updated.owner != *owner
            || updated.phase != LobbyPhase::Open
            || updated.members.iter().any(|member| !member.ready)
        {
            return Err("Lobby is not ready to start".to_string());
        }
        updated.phase = LobbyPhase::Starting;
        updated.endpoint = None;
        updated.wire_kind = None;
        updated.match_generation += 1;
        self.lobbies.insert(id.to_string(), updated.clone());
        Ok(updated)
    }

    pub fn publish(
        &mut self,
        id: &str,
        owner: &AccountId,
        match_generation: i64,
        endpoint: &str,
        wire_kind: &str,
        wire_composition: Option<&str>,
        wire_snapshot_schema: Option<i64>,
    ) -> Result<Lobby, String> {
        let mut updated = self.require(id)?;
        if updated.owner != *owner
            || updated.phase != LobbyPhase::Starting
            || updated.match_generation != match_generation
        {
            return Err("Lobby launch is no longer current".to_string());
        }
        if wire_kind == "unified"
            && (wire_composition != Some(updated.composition_digest.as_str())
                || wire_snapshot_schema != Some(updated.snapshot_schema))
        {
            return Err("Bound lobby wire does not match its prepared composition".to_string());
        }
        updated.phase = LobbyPhase::Playing;
        updated.endpoint = Some(endpoint.to_string());
        updated.wire_kind = Some(wire_kind.to_string());
        self.lobbies.insert(id.to_string(), updated.clone());
        Ok(updated)
    }

    pub fn complete(
        &mut self,
        id: &str,
        owner: &AccountId,
        match_generation: i64,
    ) -> Result<Lobby, String> {
        let mut updated = self.require(id)?;
        if updated.owner != *owner {
            return Err("Only the lobby owner can complete its match".to_string());
        }
        if updated.phase == LobbyPhase::Open || updated.match_generation != match_generation {
            return Ok(updated);
        }
        updated.phase = LobbyPhase::Open;
        updated.endpoint = None;
        updated.wire_kind = None;
        for member in &mut updated.members {
            member.ready = false;
        }
        self.lobbies.insert(id.to_string(), updated.clone());
        Ok(updated)
    }

    pub fn leave(&mut self, id: &str, account: &AccountId) -> Result<(), String> {
        let updated = self.require(id)?;
        if updated.owner == *account {
            self.lobbies.remove(id);
            return Ok(());
        }
        if !updated
            .members
            .iter()
            .any(|member| &member.account.id == account)
        {
            return Ok(());
        }
        let mut updated = updated;
        updated
            .members
            .retain(|member| &member.account.id != account);
        self.lobbies.insert(id.to_string(), updated);
        Ok(())
    }

    fn require(&self, id: &str) -> Result<Lobby, String> {
        self.lobbies
            .get(id)
            .cloned()
            .ok_or_else(|| "Lobby no longer exists".to_string())
    }
}

impl Default for LocalLobbyService {
    fn default() -> Self {
        Self::new()
    }
}

/// One ranked player row.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedPlayer {
    pub account: AccountId,
    pub score: f64,
    pub won: bool,
    pub statistics: BTreeMap<String, f64>,
}

/// A submitted match report.
#[derive(Clone, Debug, PartialEq)]
pub struct RankingReport {
    pub match_id: String,
    pub rules: String,
    pub players: Vec<RankedPlayer>,
}

/// Standing entry.
#[derive(Clone, Debug, PartialEq)]
pub struct RankingEntry {
    pub account: AccountId,
    pub matches: i64,
    pub wins: i64,
    pub score: f64,
    pub statistics: BTreeMap<String, f64>,
}

/// `LocalRankingService`.
pub struct LocalRankingService {
    reports: HashMap<String, RankingReport>,
}

impl LocalRankingService {
    pub fn new() -> Self {
        Self {
            reports: HashMap::new(),
        }
    }

    pub fn submit(&mut self, report: RankingReport) -> Result<bool, String> {
        let key = report_key(&report.rules, &report.match_id);
        if self.reports.contains_key(&key) {
            return Ok(false);
        }
        if report.match_id.is_empty() {
            return Err("Invalid ranking report".to_string());
        }
        let mut seen = HashSet::new();
        for player in &report.players {
            if !seen.insert(&player.account) {
                return Err("Invalid ranking report".to_string());
            }
            if !player.score.is_finite() {
                return Err("Invalid ranking report".to_string());
            }
            if player.statistics.values().any(|value| !value.is_finite()) {
                return Err("Invalid ranking report".to_string());
            }
        }
        self.reports.insert(key, report);
        Ok(true)
    }

    pub fn standings(&self, rules: &str) -> Vec<RankingEntry> {
        let mut entries: HashMap<AccountId, RankingEntry> = HashMap::new();
        for report in self.reports.values().filter(|report| report.rules == rules) {
            for player in &report.players {
                let entry = entries
                    .entry(player.account.clone())
                    .or_insert(RankingEntry {
                        account: player.account.clone(),
                        matches: 0,
                        wins: 0,
                        score: 0.0,
                        statistics: BTreeMap::new(),
                    });
                entry.matches += 1;
                if player.won {
                    entry.wins += 1;
                }
                entry.score += player.score;
                for (key, value) in &player.statistics {
                    *entry.statistics.entry(key.clone()).or_insert(0.0) += value;
                }
            }
        }
        let mut standings: Vec<RankingEntry> = entries.into_values().collect();
        standings.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.wins.cmp(&a.wins))
                .then_with(|| a.account.cmp(&b.account))
        });
        standings
    }

    pub fn save(&self) -> String {
        let mut keys: Vec<&String> = self.reports.keys().collect();
        keys.sort();
        let mut out = String::from("[");
        let mut first = true;
        for key in keys {
            if !first {
                out.push(',');
            }
            first = false;
            let report = &self.reports[key];
            out.push_str(&format!(
                "{{\"match\":\"{}\",\"rules\":\"{}\",\"players\":[",
                escape_json(&report.match_id),
                escape_json(&report.rules)
            ));
            let mut first_player = true;
            for player in &report.players {
                if !first_player {
                    out.push(',');
                }
                first_player = false;
                out.push_str(&format!(
                    "{{\"account\":\"{}\",\"score\":{},\"won\":{},\"statistics\":[",
                    escape_json(&player.account),
                    format_float(player.score),
                    if player.won { "true" } else { "false" }
                ));
                let mut first_stat = true;
                for (key, value) in &player.statistics {
                    if !first_stat {
                        out.push(',');
                    }
                    first_stat = false;
                    out.push_str(&format!(
                        "[\"{}\",{}]",
                        escape_json(key),
                        format_float(*value)
                    ));
                }
                out.push_str("]}");
            }
            out.push_str("]}");
        }
        out.push(']');
        out
    }

    pub fn restore(&mut self, text: &str) -> Result<(), String> {
        let reports = parse_ranking_save(text)?;
        let mut restored = LocalRankingService::new();
        for report in reports {
            if !restored.submit(report)? {
                return Err("Duplicate saved match".to_string());
            }
        }
        self.reports = restored.reports;
        Ok(())
    }
}

impl Default for LocalRankingService {
    fn default() -> Self {
        Self::new()
    }
}

/// One addon catalog row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonCatalogEntry {
    pub content: ContentId,
    pub title: String,
    pub installed: bool,
    pub download: Option<String>,
}

/// `AddonCatalogProvider` seam (retail providers stay host-side).
/// Synchronous: the TS `list` resolves through a Promise; here it returns
/// inline.
pub trait AddonCatalogProvider {
    fn list(&self) -> Vec<AddonCatalogEntry>;
}

/// `ExternalServiceState`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalServiceState {
    Available { provider: String },
    Unavailable { provider: String, reason: String },
}

fn is_account_id(value: &str) -> bool {
    value.len() == 40
        && value.starts_with("account:")
        && value["account:".len()..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_provider_id(value: &str) -> bool {
    value.contains(':')
}

fn report_key(rules: &str, match_id: &str) -> String {
    // Mirrors the TS `JSON.stringify([rules, match])` deduplication key:
    // both halves are JSON-encoded, so distinct pairs never share a key.
    format!("[\"{}\",\"{}\"]", escape_json(rules), escape_json(match_id))
}

fn hash_password(salt_hex: &str, password: &str) -> String {
    let mut material = String::with_capacity(salt_hex.len() + password.len());
    material.push_str(salt_hex);
    material.push_str(password);
    let mut current = material;
    let mut digest = sha256_hex(current.as_bytes());
    for _ in 0..1023 {
        current = digest.clone();
        digest = sha256_hex(current.as_bytes());
    }
    digest
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    let mut state = seed();
    for _ in 0..bytes {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push_str(&format!("{:02x}", (state >> 32) & 0xff));
    }
    out
}

fn seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15);
    nanos ^ 0x2545f4914f6cdd1d
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn format_float(value: f64) -> String {
    if value.is_nan() || value.is_infinite() {
        return "0".to_string();
    }
    let text = format!("{value}");
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}

fn parse_map(text: &str) -> Result<json_value, String> {
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        offset: 0,
    };
    parser.skip_ws();
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.offset != parser.bytes.len() {
        return Err("Invalid JSON save".to_string());
    }
    Ok(value)
}

#[derive(Debug)]
#[allow(non_camel_case_types)]
enum json_value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<json_value>),
    Record(HashMap<String, json_value>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.offset < self.bytes.len()
            && matches!(self.bytes[self.offset], b' ' | b'\n' | b'\r' | b'\t')
        {
            self.offset += 1;
        }
    }

    fn parse_value(&mut self) -> Result<json_value, String> {
        self.skip_ws();
        let byte = *self
            .bytes
            .get(self.offset)
            .ok_or_else(|| "Truncated JSON".to_string())?;
        match byte {
            b'{' => self.parse_record(),
            b'[' => self.parse_list(),
            b'"' => Ok(json_value::Text(self.parse_text()?)),
            b't' => self.parse_literal("true", json_value::Bool(true)),
            b'f' => self.parse_literal("false", json_value::Bool(false)),
            b'n' => self.parse_literal("null", json_value::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err("Invalid JSON value".to_string()),
        }
    }

    fn parse_literal(&mut self, literal: &str, value: json_value) -> Result<json_value, String> {
        if self.bytes[self.offset..].starts_with(literal.as_bytes()) {
            self.offset += literal.len();
            Ok(value)
        } else {
            Err("Invalid JSON literal".to_string())
        }
    }

    fn parse_record(&mut self) -> Result<json_value, String> {
        self.offset += 1;
        let mut record = HashMap::new();
        self.skip_ws();
        if self.bytes.get(self.offset) == Some(&b'}') {
            self.offset += 1;
            return Ok(json_value::Record(record));
        }
        loop {
            self.skip_ws();
            let key = self.parse_text()?;
            self.skip_ws();
            if self.bytes.get(self.offset) != Some(&b':') {
                return Err("Invalid JSON record".to_string());
            }
            self.offset += 1;
            let value = self.parse_value()?;
            record.insert(key, value);
            self.skip_ws();
            match self.bytes.get(self.offset) {
                Some(&b',') => self.offset += 1,
                Some(&b'}') => {
                    self.offset += 1;
                    return Ok(json_value::Record(record));
                }
                _ => return Err("Invalid JSON record tail".to_string()),
            }
        }
    }

    fn parse_list(&mut self) -> Result<json_value, String> {
        self.offset += 1;
        let mut values = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.offset) == Some(&b']') {
            self.offset += 1;
            return Ok(json_value::List(values));
        }
        loop {
            let value = self.parse_value()?;
            values.push(value);
            self.skip_ws();
            match self.bytes.get(self.offset) {
                Some(&b',') => self.offset += 1,
                Some(&b']') => {
                    self.offset += 1;
                    return Ok(json_value::List(values));
                }
                _ => return Err("Invalid JSON list tail".to_string()),
            }
        }
    }

    fn parse_text(&mut self) -> Result<String, String> {
        if self.bytes.get(self.offset) != Some(&b'"') {
            return Err("Invalid JSON text".to_string());
        }
        self.offset += 1;
        let mut out = String::new();
        while let Some(&byte) = self.bytes.get(self.offset) {
            self.offset += 1;
            if byte == b'"' {
                return Ok(out);
            }
            if byte == b'\\' {
                let escaped = *self
                    .bytes
                    .get(self.offset)
                    .ok_or_else(|| "Truncated JSON escape".to_string())?;
                self.offset += 1;
                match escaped {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    b'u' => {
                        if self.offset + 4 > self.bytes.len() {
                            return Err("Invalid JSON unicode escape".to_string());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.offset..self.offset + 4])
                            .map_err(|_| "Invalid JSON unicode escape".to_string())?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| "Invalid JSON unicode escape".to_string())?;
                        let ch = char::from_u32(code)
                            .ok_or_else(|| "Invalid JSON unicode escape".to_string())?;
                        out.push(ch);
                        self.offset += 4;
                    }
                    _ => return Err("Invalid JSON escape".to_string()),
                }
            } else if byte < 0x20 {
                return Err("Invalid JSON control character".to_string());
            } else {
                let start = self.offset - 1;
                let mut end = self.offset;
                while end < self.bytes.len() && (self.bytes[end] & 0xc0) == 0x80 {
                    end += 1;
                }
                let text = std::str::from_utf8(&self.bytes[start..end])
                    .map_err(|_| "Invalid JSON text encoding".to_string())?;
                out.push_str(text);
                self.offset = end;
            }
        }
        Err("Truncated JSON text".to_string())
    }

    fn parse_number(&mut self) -> Result<json_value, String> {
        let start = self.offset;
        while self.offset < self.bytes.len()
            && matches!(
                self.bytes[self.offset],
                b'-' | b'+' | b'0'..=b'9' | b'.' | b'e' | b'E'
            )
        {
            self.offset += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.offset])
            .map_err(|_| "Invalid JSON number".to_string())?;
        let number = text
            .parse::<f64>()
            .map_err(|_| "Invalid JSON number".to_string())?;
        if !number.is_finite() {
            return Err("Invalid JSON number".to_string());
        }
        Ok(json_value::Number(number))
    }
}

fn parse_account_save(text: &str) -> Result<HashMap<String, AccountRecord>, String> {
    let root = parse_map(text)?;
    let json_value::Record(root) = root else {
        return Err("Invalid local account save".to_string());
    };
    match root.get("version") {
        Some(json_value::Number(1.0)) => {}
        _ => return Err("Invalid local account save".to_string()),
    }
    let json_value::List(rows) = root
        .get("accounts")
        .ok_or_else(|| "Invalid local account save".to_string())?
    else {
        return Err("Invalid local account save".to_string());
    };
    let mut accounts = HashMap::new();
    let mut ids = HashSet::new();
    for row in rows {
        let json_value::Record(row) = row else {
            return Err("Invalid account record".to_string());
        };
        let json_value::Record(account) = row
            .get("account")
            .ok_or_else(|| "Invalid account record".to_string())?
        else {
            return Err("Invalid account record".to_string());
        };
        let (
            Some(json_value::Text(id)),
            Some(json_value::Text(name)),
            Some(json_value::Text(salt)),
            Some(json_value::Text(hash)),
        ) = (
            account.get("id"),
            account.get("name"),
            row.get("salt"),
            row.get("passwordHash"),
        )
        else {
            return Err("Invalid account fields".to_string());
        };
        if !is_account_id(id)
            || name.is_empty()
            || salt.len() != 32
            || !salt
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || accounts.contains_key(name)
            || ids.contains(id)
        {
            return Err("Invalid account fields".to_string());
        }
        ids.insert(id.clone());
        accounts.insert(
            name.clone(),
            AccountRecord {
                account: Account {
                    id: id.clone(),
                    name: name.clone(),
                },
                salt_hex: salt.clone(),
                password_hash_hex: hash.clone(),
            },
        );
    }
    Ok(accounts)
}

fn parse_ranking_save(text: &str) -> Result<Vec<RankingReport>, String> {
    let root = parse_map(text)?;
    let json_value::List(rows) = root else {
        return Err("Invalid ranking save".to_string());
    };
    let mut reports = Vec::new();
    for row in &rows {
        let json_value::Record(row) = row else {
            return Err("Invalid ranking report".to_string());
        };
        let (
            Some(json_value::Text(match_id)),
            Some(json_value::Text(rules)),
            Some(json_value::List(players)),
        ) = (row.get("match"), row.get("rules"), row.get("players"))
        else {
            return Err("Invalid ranking report".to_string());
        };
        if !is_provider_id(rules) {
            return Err("Invalid ranking report".to_string());
        }
        let mut parsed_players = Vec::new();
        for player in players {
            let json_value::Record(player) = player else {
                return Err("Invalid ranked player".to_string());
            };
            let (
                Some(json_value::Text(account)),
                Some(json_value::Number(score)),
                Some(json_value::Bool(won)),
                Some(json_value::List(pairs)),
            ) = (
                player.get("account"),
                player.get("score"),
                player.get("won"),
                player.get("statistics"),
            )
            else {
                return Err("Invalid ranked player".to_string());
            };
            if !is_account_id(account) {
                return Err("Invalid ranked player".to_string());
            }
            let mut statistics = BTreeMap::new();
            for pair in pairs {
                let json_value::List(pair) = pair else {
                    return Err("Invalid rank statistic".to_string());
                };
                if pair.len() != 2 {
                    return Err("Invalid rank statistic".to_string());
                }
                let (json_value::Text(key), json_value::Number(value)) = (&pair[0], &pair[1])
                else {
                    return Err("Invalid rank statistic".to_string());
                };
                statistics.insert(key.clone(), *value);
            }
            parsed_players.push(RankedPlayer {
                account: account.clone(),
                score: *score,
                won: *won,
                statistics,
            });
        }
        reports.push(RankingReport {
            match_id: match_id.clone(),
            rules: rules.clone(),
            players: parsed_players,
        });
    }
    Ok(reports)
}
