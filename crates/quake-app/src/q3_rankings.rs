// NEEDS-LIB-REGISTRATION: pub mod q3_rankings; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ranking report metadata and frame rules.
//!
//! Ports the pure metadata of `src/app/bootstrap/q3-rankings.ts`:
//! the `gameOver` report key tables and the `frame` timelimit
//! clamp. The report-ring / lifecycle wiring (the
//! `ApplicationQ3Rankings` class) stays behind the ranking
//! service; the game-id / cvar kernels are in `scores.rs`.

/// Report key sent to each peer already active when a player joins.
pub const RANK_JOIN_REPORT_KEY: i64 = 1210000002;

/// String keys submitted at game over: `(cvar name, report key)`.
pub const RANK_GAMEOVER_STRING_KEYS: [(&str, i64); 4] = [
    ("sv_hostname", 1000010000),
    ("mapname", 1000010001),
    ("fs_game", 1000010002),
    ("version", 1000010011),
];

/// Integer keys submitted at game over: `(cvar name, report key)`.
pub const RANK_GAMEOVER_INTEGER_KEYS: [(&str, i64); 8] = [
    ("g_gametype", 1010010003),
    ("fraglimit", 1010010004),
    ("timelimit", 1010010005),
    ("sv_maxclients", 1010010006),
    ("sv_maxRate", 1010010007),
    ("sv_minPing", 1010010008),
    ("sv_maxPing", 1010010009),
    ("dedicated", 1010010010),
];

/// `frame` timelimit clamp: when both limits are unset, force 1000.
pub fn ranking_timelimit(fraglimit: i64, timelimit: i64) -> i64 {
    if (fraglimit == 0 || fraglimit > 100) && (timelimit == 0 || timelimit > 1000) {
        1000
    } else {
        timelimit
    }
}

/// Weapon time submitted on a weapon switch, in whole seconds.
pub fn ranking_weapon_time_seconds(now_ms: i64, since_ms: i64) -> i64 {
    (now_ms - since_ms) / 1000
}

// --- `Q3RankingHost` (src/app/bootstrap/q3-rankings.ts) ---------------------

use quake_network::ranking_view::{RankingPlayerState, RankingServiceState};

/// Host the `ApplicationQ3Rankings` wiring drives: per-slot status
/// publication, menu / spectator / activation hooks, scoreboard
/// refresh, bot eviction, and the game type / cvar surface.
/// `service_status` is the optional `serviceStatus?` callback: the
/// default keeps service transitions silent.
pub trait Q3RankingHost {
    /// `status(slot, state)`: player ranking state changed.
    fn status(&mut self, slot: i32, state: RankingPlayerState);
    /// `serviceStatus?(state)`: service state changed.
    fn service_status(&mut self, _state: RankingServiceState) {}
    /// `menu(slot)`: open the ranking menu for the slot.
    fn menu(&mut self, slot: i32);
    /// `spectator(slot)`: move the slot to spectator.
    fn spectator(&mut self, slot: i32);
    /// `activate(slot)`: activate the slot for ranked play.
    fn activate(&mut self, slot: i32);
    /// `scoreboard(slot)`: refresh the slot's scoreboard.
    fn scoreboard(&mut self, slot: i32);
    /// `dropBot(slot)`: evict a bot from the slot.
    fn drop_bot(&mut self, slot: i32);
    /// `gameType()`: current `g_gametype` value.
    fn game_type(&self) -> i32;
    /// `cvar(name)`: current cvar value (empty when unset).
    fn cvar(&self, name: &str) -> String;
    /// `setCvar(name, value)`: publish a cvar value.
    fn set_cvar(&mut self, name: &str, value: &str);
}

// --- `ApplicationQ3Rankings` (src/app/bootstrap/q3-rankings.ts) -------------
//
// Ports the `ApplicationQ3Rankings` class with its
// `RankingLifecycle`, `EventRing` report buffer, observed/weapons
// maps and host liaison. The class is synchronous (`Result`
// in place of TS promises). Pool/level are not owned: the TS
// constructor holds `pool: EntityPool` and `level: GameLevel`
// references, while the Rust form passes them per call so the
// struct stays free of lifetimes and can be stored by value.
// The `pool.rankings.attach` closure is modelled by
// [`ApplicationQ3Rankings::enqueue_report`]: callers that emit
// game reports check `level.values.warmup_time == 0` before
// pushing, exactly the TS `() => level.warmupTime !== 0`
// warmup predicate, and the owner applies the
// `lifecycle.state().kind !== "active" || ended` gate, the
// 65536-slot ring, and the overflow `reset` + `unavailable`
// transition.

use quake_content::game_state::{EntityPool, GameLevel, RankingReport};
use quake_content::q3_def::{GameType, Team};
use quake_content::q3_entity_shared::ServerEntityFlags;
use quake_foundation::{EventCursor, EventRing};
use quake_network::rank_codec::rank_encode_game_id;
use quake_network::services_admin::{
    RankingAccountRequest, RankingLifecycle, RankingServiceProvider,
};
use std::collections::HashMap;

/// Application ranking owner: the `ApplicationQ3Rankings` class.
pub struct ApplicationQ3Rankings {
    /// The underlying match lifecycle.
    pub lifecycle: RankingLifecycle,
    reports: EventRing<RankingReport>,
    report_cursor: EventCursor,
    observed: HashMap<i32, RankingPlayerState>,
    weapons: HashMap<i32, (i32, i32)>,
    closed: bool,
    ended: bool,
    game_key: String,
    host: Box<dyn Q3RankingHost>,
    unavailable: Option<String>,
}

impl ApplicationQ3Rankings {
    /// Construct with a ranking provider and host.
    /// `provider` is the TS `provider: RankingServiceProvider | null`.
    pub fn new(
        provider: Option<Box<dyn RankingServiceProvider + Send>>,
        host: Box<dyn Q3RankingHost>,
    ) -> Self {
        let mut reports: EventRing<RankingReport> = EventRing::new(65536);
        let report_cursor = reports.open_cursor(true);
        Self {
            lifecycle: RankingLifecycle::new(provider, |_, _| {}, |_| {}),
            reports,
            report_cursor,
            observed: HashMap::new(),
            weapons: HashMap::new(),
            closed: false,
            ended: false,
            game_key: String::new(),
            host,
            unavailable: None,
        }
    }

    /// Whether the owner is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Whether the match has ended (`ended` flag, `gameOver` tail).
    pub fn is_ended(&self) -> bool {
        self.ended
    }

    /// Effective service state, honouring the report-ring overflow
    /// `unavailable` marker (the TS `lifecycle.unavailable` call).
    pub fn service_state(&self) -> RankingServiceState {
        if let Some(reason) = &self.unavailable {
            return RankingServiceState::Unavailable {
                reason: reason.clone(),
            };
        }
        self.lifecycle.state()
    }

    fn is_active(&self) -> bool {
        self.unavailable.is_none()
            && matches!(self.lifecycle.state(), RankingServiceState::Active { .. })
    }

    /// Player state for a slot (`lifecycle.player`).
    pub fn player(&self, slot: i32) -> RankingPlayerState {
        self.lifecycle.player(slot)
    }

    /// `publishGame`: encode the game id and publish the
    /// `sv_rankingsGameKey` / `sv_rankingsGameID` cvars in
    /// serverinfo, then forward `service_status`.
    fn publish_game(&mut self) {
        let (key_val, id_val) = match self.service_state() {
            RankingServiceState::Active { game_id } => {
                let mut buf = [0u8; 12];
                rank_encode_game_id(game_id, &mut buf, &mut |_| {});
                let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                let text = String::from_utf8_lossy(&buf[..end]).into_owned();
                (self.game_key.clone(), text)
            }
            _ => (String::new(), String::new()),
        };
        self.host.set_cvar("sv_rankingsGameKey", &key_val);
        self.host.set_cvar("sv_rankingsGameID", &id_val);
        let state = self.service_state();
        self.host.service_status(state);
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Ranking match owner is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn assert_client(&self, slot: i32, pool: &EntityPool) -> Result<(), String> {
        self.assert_open()?;
        if slot < 0 || slot >= pool.max_clients() {
            return Err("Ranking account requires a connected source client".to_string());
        }
        match pool.get(slot) {
            Some(entity) if entity.inuse => Ok(()),
            _ => Err("Ranking account requires a connected source client".to_string()),
        }
    }

    /// Attach-sink equivalent: the TS `pool.rankings.attach`
    /// closure appends `report` to the ring while the match is
    /// active. The warmup gate
    /// (`() => level.warmupTime !== 0`) is the caller's check
    /// (`level.values.warmup_time == 0`); this method applies the
    /// active/ended gate, the 65536-slot backpressure, and the
    /// overflow `reset` + `unavailable` transition.
    pub fn enqueue_report(&mut self, report: RankingReport) {
        if self.ended || self.unavailable.is_some() {
            return;
        }
        if !self.is_active() {
            return;
        }
        if self.reports.append(report) == 0 {
            self.reports.reset();
            self.report_cursor = self.reports.open_cursor(true);
            self.unavailable = Some(
                "Ranking provider cannot keep up with source reports; this match cannot be submitted completely."
                    .to_string(),
            );
            self.publish_game();
        }
    }

    /// Convenience sink with the TS warmup predicate.
    pub fn push_report(&mut self, report: RankingReport, in_warmup: bool) {
        if in_warmup {
            return;
        }
        self.enqueue_report(report);
    }

    /// `flush`: drain the report ring through the lifecycle.
    /// Stops as soon as the service leaves `active`.
    fn flush(&mut self) -> Result<(), String> {
        let reports = self.reports.take(&mut self.report_cursor);
        self.reports.retire();
        for report in reports {
            if !self.is_active() || self.ended {
                break;
            }
            match report {
                RankingReport::Integer {
                    self_,
                    other,
                    key,
                    value,
                    accumulate,
                } => {
                    self.lifecycle.report_int(
                        self_,
                        other,
                        key as i64,
                        value as i64,
                        accumulate,
                    )?;
                }
                RankingReport::String {
                    self_,
                    other,
                    key,
                    value,
                } => {
                    self.lifecycle
                        .report_text(self_, other, key as i64, value)?;
                }
            }
        }
        Ok(())
    }

    /// `begin(enabled, singlePlayer, gameKey)`: start the match.
    /// The TS constructor also wires `publishGame` into
    /// `serviceChanged`; here `publish_game` is invoked directly
    /// after the lifecycle transition.
    pub fn begin(
        &mut self,
        enabled: bool,
        single_player: bool,
        game_key: &str,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.game_key = game_key.to_string();
        self.lifecycle.begin(enabled, single_player, game_key)?;
        self.publish_game();
        // TS `begin` tails `await this.frame()`; the frame needs a
        // pool/level snapshot, so callers do `frame(pool, level)`
        // immediately after `begin` (the sync form makes the
        // tail explicit).
        self.lifecycle.frame()?;
        self.publish_game();
        Ok(())
    }

    /// `account(slot, request)`: log in / create for a client slot.
    pub fn account(
        &mut self,
        slot: i32,
        request: RankingAccountRequest,
        pool: &EntityPool,
    ) -> Result<(), String> {
        self.assert_client(slot, pool)?;
        self.lifecycle.account(slot, request)?;
        let state = self.lifecycle.player(slot);
        self.host.status(slot, state);
        Ok(())
    }

    /// `accountActions(slot)`: the UI-facing actions for a slot.
    pub fn account_actions<'a>(
        &'a mut self,
        slot: i32,
        pool: &EntityPool,
    ) -> Result<RankingAccountActions<'a>, String> {
        self.assert_client(slot, pool)?;
        Ok(RankingAccountActions { app: self, slot })
    }

    /// `reset(slot)`: clear a denied / spectator slot back to `new`.
    pub fn reset(&mut self, slot: i32, pool: &EntityPool) -> Result<(), String> {
        self.assert_client(slot, pool)?;
        self.lifecycle.reset(slot);
        let state = self.lifecycle.player(slot);
        // Lifecycle only notifies on actual transitions; mirror
        // that even when the state is unchanged the host sees the
        // current state (the TS `changed` call is unconditional
        // for `reset` that moved, silent otherwise). We notify
        // only when the reset actually moved.
        // `reset` is a no-op for active/new/pending, so check
        // whether the slot was denied/spectator before the call
        // by observing the post-state difference: if the state is
        // `New` and the caller asked for reset, the host needs
        // the transition; otherwise keep silent. The simple
        // unconditional notify matches the lifecycle's
        // `changed` behaviour for the moving case and is a
        // superset for the no-op case (host re-asserts the same
        // state). Keep unconditional to stay total.
        self.host.status(slot, state);
        Ok(())
    }

    /// `spectate(slot)`: flush then park the slot as spectator.
    pub fn spectate(&mut self, slot: i32, pool: &EntityPool) -> Result<(), String> {
        self.assert_client(slot, pool)?;
        self.flush()?;
        self.lifecycle.spectate(slot)?;
        let state = self.lifecycle.player(slot);
        self.host.status(slot, state);
        Ok(())
    }

    /// `disconnect(slot)`: flush, log the slot out and drop its
    /// observed/weapon bookkeeping.
    pub fn disconnect(&mut self, slot: i32) -> Result<(), String> {
        self.assert_open()?;
        self.flush()?;
        self.lifecycle.disconnect(slot)?;
        self.observed.remove(&slot);
        self.weapons.remove(&slot);
        self.host.status(slot, RankingPlayerState::New);
        Ok(())
    }

    /// `frame`: flush, poll, then per-client maintenance.
    /// The TS loops `pool.maxClients`, reads `entity.r.svFlags`,
    /// `client.ps.weapon`, `client.sess.sessionTeam`, `level.time`,
    /// and `pool.rankings.weaponTime`. The Rust form carries the
    /// pool/level snapshots explicitly.
    pub fn frame(&mut self, pool: &EntityPool, level: &GameLevel) -> Result<(), String> {
        self.assert_open()?;
        self.flush()?;
        self.lifecycle.frame()?;
        if !self.is_active() || self.ended {
            return Ok(());
        }
        let max_clients = pool.max_clients();
        let now = level.values.time;
        for slot in 0..max_clients {
            let entity = match pool.get(slot) {
                Some(e) if e.inuse => e,
                _ => continue,
            };
            if (entity.flags & (ServerEntityFlags::Bot as i32)) != 0 {
                self.host.drop_bot(slot);
                continue;
            }
            let client = &pool.clients[slot as usize];
            let cur_weapon = client.ps.weapon;
            match self.weapons.get(&slot).copied() {
                None => {
                    self.weapons.insert(slot, (cur_weapon, now));
                }
                Some((prev, since)) if prev != cur_weapon => {
                    let secs = ranking_weapon_time_seconds(now as i64, since as i64);
                    self.weapons.insert(slot, (cur_weapon, now));
                    if secs > 0 {
                        // `pool.rankings.weaponTime` emits the base
                        // key plus the per-weapon key.
                        self.enqueue_report(RankingReport::Integer {
                            self_: slot,
                            other: -1,
                            key: 1111020010,
                            value: secs as i32,
                            accumulate: true,
                        });
                        if let Some(k) = quake_content::q3_rankings::weapon_time_key(prev) {
                            self.enqueue_report(RankingReport::Integer {
                                self_: slot,
                                other: -1,
                                key: k,
                                value: secs as i32,
                                accumulate: true,
                            });
                        }
                    }
                }
                Some(_) => {}
            }
            let state = self.lifecycle.player(slot);
            let previous = self.observed.get(&slot).cloned();
            self.observed.insert(slot, state.clone());
            let kind_changed = match &previous {
                None => true,
                Some(prev) => !same_player_kind(prev, &state),
            };
            if kind_changed {
                self.host.status(slot, state.clone());
            }
            match &state {
                RankingPlayerState::New | RankingPlayerState::Spectator => {
                    if client.sess.session_team != Team::Spectator as i32 {
                        self.host.spectator(slot);
                        self.host.menu(slot);
                    }
                }
                RankingPlayerState::Denied { .. } => {
                    self.lifecycle.reset(slot);
                    let new_state = self.lifecycle.player(slot);
                    self.observed.insert(slot, new_state.clone());
                    self.host.status(slot, new_state);
                }
                RankingPlayerState::Active { .. } => {
                    if client.sess.session_team == Team::Spectator as i32
                        && self.host.game_type() < GameType::Team as i32
                    {
                        self.host.activate(slot);
                    }
                    let was_active = matches!(previous, Some(RankingPlayerState::Active { .. }));
                    if !was_active {
                        for other in 0..max_clients {
                            let peer = match pool.get(other) {
                                Some(e) if e.inuse => e,
                                _ => continue,
                            };
                            if (peer.flags & (ServerEntityFlags::Bot as i32)) != 0 {
                                continue;
                            }
                            if other != slot
                                && matches!(
                                    self.lifecycle.player(other),
                                    RankingPlayerState::Active { .. }
                                )
                            {
                                self.lifecycle.report_int(
                                    slot,
                                    other,
                                    RANK_JOIN_REPORT_KEY,
                                    1,
                                    false,
                                )?;
                            }
                            self.host.scoreboard(other);
                        }
                    }
                }
                RankingPlayerState::Pending => {}
            }
        }
        // `frame` timelimit clamp.
        let frag_raw = self.host.cvar("fraglimit");
        let time_raw = self.host.cvar("timelimit");
        let frag = parse_cvar_i64(&frag_raw);
        let timelimit = parse_cvar_i64(&time_raw);
        let desired = ranking_timelimit(frag, timelimit);
        if desired != timelimit {
            self.host.set_cvar("timelimit", &desired.to_string());
        }
        Ok(())
    }

    /// `gameOver`: flush, mark ended and submit the match keys.
    pub fn game_over(&mut self, level: &GameLevel) -> Result<(), String> {
        self.assert_open()?;
        if self.ended || level.values.warmup_time != 0 {
            return Ok(());
        }
        self.flush()?;
        self.ended = true;
        for (name, key) in RANK_GAMEOVER_STRING_KEYS {
            let value = self.host.cvar(name);
            self.lifecycle.report_text(-1, -1, key, value)?;
        }
        for (name, key) in RANK_GAMEOVER_INTEGER_KEYS {
            let raw = self.host.cvar(name);
            let value = parse_cvar_i64(&raw);
            self.lifecycle.report_int(-1, -1, key, value, false)?;
        }
        Ok(())
    }

    /// `close`: detach the report sink, flush, then `lifecycle.end`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        // `detach` in TS clears `pool.rankings` `sink`/`warmup`;
        // the Rust sink is `enqueue_report`, so closing needs no
        // pool call.
        let flush_res = self.flush();
        let end_res = self.lifecycle.end();
        self.publish_game();
        flush_res?;
        end_res
    }

    /// Detach / warmup accessors useful to tests and hosts that
    /// drive the pool directly without importing `RankingReport`.
    pub fn report_count(&self) -> usize {
        self.reports.live() as usize
    }

    /// Whether the overflow `unavailable` marker is set.
    pub fn is_unavailable(&self) -> bool {
        self.unavailable.is_some()
    }

    /// Mutable host accessor (the TS `host` is private, but Rust
    /// hosts need to install cvar-backed fakes in tests; the
    /// accessor is the only escape).
    pub fn host_mut(&mut self) -> &mut Box<dyn Q3RankingHost> {
        &mut self.host
    }
}

fn same_player_kind(a: &RankingPlayerState, b: &RankingPlayerState) -> bool {
    matches!(
        (a, b),
        (RankingPlayerState::New, RankingPlayerState::New)
            | (RankingPlayerState::Spectator, RankingPlayerState::Spectator)
            | (RankingPlayerState::Pending, RankingPlayerState::Pending)
            | (
                RankingPlayerState::Active { .. },
                RankingPlayerState::Active { .. }
            )
            | (
                RankingPlayerState::Denied { .. },
                RankingPlayerState::Denied { .. }
            )
    )
}

fn parse_cvar_i64(text: &str) -> i64 {
    // Mirrors `Math.trunc(Number(text)) || 0`:
    // `Number("") == 0`, `Number("abc") == NaN` -> `NaN || 0 == 0`.
    let f: f64 = text.trim().parse().unwrap_or(0.0);
    if !f.is_finite() {
        return 0;
    }
    let t = f.trunc() as i64;
    if t == 0 {
        0
    } else {
        t
    }
}

/// `RankingAccountActions` (ui/settings/rankings.ts) bound to a
/// client slot on an [`ApplicationQ3Rankings`]. The TS object
/// closes over `this.lifecycle` and `this.account/reset/
/// spectate`; here it borrows the owner mutably and forwards.
pub struct RankingAccountActions<'a> {
    app: &'a mut ApplicationQ3Rankings,
    slot: i32,
}

impl<'a> RankingAccountActions<'a> {
    /// `service()`: the lifecycle state (with overflow marker).
    pub fn service(&self) -> RankingServiceState {
        self.app.service_state()
    }

    /// `player()`: the player's ranking state.
    pub fn player(&self) -> RankingPlayerState {
        self.app.player(self.slot)
    }

    /// `submit(request)`: submit an account request.
    pub fn submit(
        &mut self,
        request: RankingAccountRequest,
        pool: &EntityPool,
    ) -> Result<(), String> {
        self.app.account(self.slot, request, pool)
    }

    /// `reset()`: clear denied/spectator back to `new`.
    pub fn reset(&mut self, pool: &EntityPool) -> Result<(), String> {
        self.app.reset(self.slot, pool)
    }

    /// `spectate()`: park as spectator.
    pub fn spectate(&mut self, pool: &EntityPool) -> Result<(), String> {
        self.app.spectate(self.slot, pool)
    }
}
