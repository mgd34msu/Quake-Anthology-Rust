// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state presentation kernels. Pure core of
//! `src/content/q3/presentation/player-state.ts` (cg_playerstate.c):
//! ammo scoring, damage kicks, reward stack, and warning thresholds.

pub const LOCAL_SOUND: i32 = 6;
pub const ANNOUNCER: i32 = 7;
pub const AMMO_SLOW_WEIGHT: i32 = 1000;
pub const AMMO_FAST_WEIGHT: i32 = 200;
pub const AMMO_SUFFICIENT: i32 = 5000;
pub const KICK_HEALTH_SCALE: f64 = 40.0;
pub const KICK_MIN: f64 = 5.0;
pub const KICK_MAX: f64 = 10.0;
pub const KICK_DURATION: i32 = 500;
pub const DAMAGE_LANES: i32 = 1;
pub const REWARD_STACK_CAP: i32 = 9;
pub const RANK_TIE: i32 = 0x4000;
pub const EVENT_BACKTRACE: i32 = 16;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Ammo reservoir score across owned weapons, short-circuiting past 5000.
pub fn ammo_score(ammos: &[(i32, bool)]) -> i32 {
    let mut total = 0i32;
    for (ammo, slow) in ammos {
        total = total.wrapping_add(ammo.wrapping_mul(if *slow {
            AMMO_SLOW_WEIGHT
        } else {
            AMMO_FAST_WEIGHT
        }));
        if total >= AMMO_SUFFICIENT {
            return total;
        }
    }
    total
}

/// Damage kick: health-scaled, clamped to [5, 10].
pub fn damage_kick(damage: i32, health: i32) -> f64 {
    let scale = if health < 40 {
        1.0
    } else {
        f(KICK_HEALTH_SCALE / health as f64)
    };
    f(f(damage as f64) * scale).clamp(KICK_MIN, KICK_MAX)
}

/// Damage X/Y clamped into [-1, 1].
pub fn clamp_damage(value: f64) -> f64 {
    value.clamp(-1.0, 1.0)
}

/// Damage kick end time: time + 500.
pub fn kick_end_time(time: i32) -> i32 {
    time.wrapping_add(KICK_DURATION)
}

/// Attackee armor/health packed bytes.
pub fn attackee_packed(armor: i32, health: i32) -> (i32, i32) {
    (armor & 255, health >> 8)
}

/// High-armor hit sound gate.
pub fn high_armor_hit(armor: i32) -> bool {
    armor > 50
}

/// Reward stack full past 9 entries.
pub fn reward_full(stack: i32) -> bool {
    stack >= REWARD_STACK_CAP
}

/// Timelimit warning thresholds in ms (sudden death, 1-minute, 5-minute).
pub fn timelimit_msec(warning: u8, limit_minutes: i32) -> i32 {
    match warning {
        4 => limit_minutes
            .wrapping_add(2)
            .wrapping_mul(60)
            .wrapping_mul(1000),
        2 => (limit_minutes - 1).wrapping_mul(60).wrapping_mul(1000),
        _ => (limit_minutes - 5).wrapping_mul(60).wrapping_mul(1000),
    }
}

/// Fraglimit warning scores (1/2/3 frags remaining).
pub fn fraglimit_score(warning: u8, fraglimit: i32) -> i32 {
    match warning {
        4 => fraglimit - 1,
        2 => fraglimit - 2,
        _ => fraglimit - 3,
    }
}

// --- Live layer: PlayerStateRuntime ---
// Port of `PlayerStateRuntime` in `src/content/q3/presentation/player-state.ts`:
// ammo warnings, damage kicks, respawn bookkeeping, predictable-event
// backtrace, and the reward stack.

/// `PlayerStateHost` seam.
pub trait PlayerStateHost {
    fn start_local_sound(&mut self, sound: &str, channel: i32);
    fn add_buffered_sound(&mut self, sound: &str);
    fn print(&mut self, text: &str);
    fn weapon_hud_warning(&self) -> Option<&'static str>;
    /// `entityEvent` dispatch (entityEvent leg of `cg_playerstate.c`).
    /// Defaults to no-op; hosts that present events override it.
    fn entity_event(&mut self, _event: i32, _parm: i32) {}
    /// Whether to warn on a changed predicted event.
    fn show_miss(&self) -> bool {
        false
    }
    /// `predictedPlayerState` queue refill gate (mirrors `showMiss` warning).
    fn pain_event(&mut self, _health: i32) {}
}

/// Damage channel state (`damageFeedback`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageKick {
    pub x: f64,
    pub y: f64,
    pub roll: f64,
    pub pitch: f64,
    pub value: f64,
}

/// `PlayerStateRuntime` live state.
#[derive(Debug, Clone)]
pub struct PlayerStateRuntime {
    pub time: i32,
    pub attacker_time: i32,
    pub low_ammo_warning: i32,
    pub damage: DamageKick,
    pub damage_time: i32,
    pub damage_kick_end: f64,
    pub reward_stack: Vec<&'static str>,
    pub predictable: [i32; EVENT_BACKTRACE as usize],
    pub event_sequence: i32,
    pub view_axis: [[f64; 3]; 3],
}

impl Default for PlayerStateRuntime {
    fn default() -> Self {
        Self {
            time: 0,
            attacker_time: 0,
            low_ammo_warning: 0,
            damage: DamageKick {
                x: 0.0,
                y: 0.0,
                roll: 0.0,
                pitch: 0.0,
                value: 0.0,
            },
            damage_time: 0,
            damage_kick_end: 0.0,
            reward_stack: Vec::new(),
            predictable: [0; EVENT_BACKTRACE as usize],
            event_sequence: 0,
            view_axis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }
}

impl PlayerStateRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `checkAmmo` — empty/low warning edge with one sound.
    pub fn check_ammo<H: PlayerStateHost>(&mut self, host: &mut H, ammos: &[(i32, bool)]) {
        if let Some(warning) = host.weapon_hud_warning() {
            let next = match warning {
                "empty" => 2,
                "low" => 1,
                _ => 0,
            };
            let previous = self.low_ammo_warning;
            self.low_ammo_warning = next;
            if next != 0 && next != previous {
                host.start_local_sound("noAmmoSound", LOCAL_SOUND);
            }
            return;
        }
        let total = ammo_score(ammos);
        if total >= AMMO_SUFFICIENT {
            self.low_ammo_warning = 0;
            return;
        }
        let previous = self.low_ammo_warning;
        self.low_ammo_warning = if total == 0 { 2 } else { 1 };
        if self.low_ammo_warning != previous {
            host.start_local_sound("noAmmoSound", LOCAL_SOUND);
        }
    }

    /// `damageFeedback` kick from directional bytes.
    pub fn damage_feedback(&mut self, yaw_byte: i32, pitch_byte: i32, damage: i32, health: i32, server_time: i32) {
        self.attacker_time = self.time;
        let kick = damage_kick(damage, health);
        if yaw_byte == 255 && pitch_byte == 255 {
            self.damage.x = 0.0;
            self.damage.y = 0.0;
            self.damage.roll = 0.0;
            self.damage.pitch = -kick;
        } else {
            self.directional_kick(yaw_byte, pitch_byte, damage, health, self.view_axis);
        }
        self.damage.value = kick.min(10.0);
        self.damage_kick_end = kick_end_time(self.time) as f64;
        self.damage_time = server_time;
    }

    /// Directional kick with host view axis.
    pub fn directional_kick(&mut self, yaw_byte: i32, pitch_byte: i32, damage: i32, health: i32, view_axis: [[f64; 3]; 3]) {
        let kick = damage_kick(damage, health);
        let pitch = f(f(f(pitch_byte as f64) / 255.0) * 360.0);
        let yaw = f(f(f(yaw_byte as f64) / 255.0) * 360.0);
        let forward = angle_forward(pitch, yaw);
        let direction = [-forward[0], -forward[1], -forward[2]];
        let front = direction[0] * view_axis[0][0] + direction[1] * view_axis[0][1] + direction[2] * view_axis[0][2];
        let left = direction[0] * view_axis[1][0] + direction[1] * view_axis[1][1] + direction[2] * view_axis[1][2];
        let up = direction[0] * view_axis[2][0] + direction[1] * view_axis[2][1] + direction[2] * view_axis[2][2];
        let distance = f(f(f(front * front) + f(left * left)).sqrt()).max(0.1);
        let front = front.max(0.1);
        self.damage.roll = f(kick * left);
        self.damage.pitch = f(-kick * front);
        self.damage.x = clamp_damage(-left / front);
        self.damage.y = clamp_damage(up / distance);
        self.damage.value = kick.min(10.0);
    }

    /// `respawn` bookkeeping — teleport + weapon select.
    pub fn respawn(&mut self, weapon: i32) -> (bool, i32, i32) {
        (true, self.time, weapon)
    }

    /// Reward stack push with the 9-cap.
    pub fn push_reward(&mut self, medal: &'static str) -> bool {
        if reward_full(self.reward_stack.len() as i32) {
            return false;
        }
        self.reward_stack.push(medal);
        true
    }

    /// Predictable-event backtrace window check.
    pub fn event_changed(&self, index: i32, current_event: i32) -> bool {
        if index < self.event_sequence.wrapping_sub(EVENT_BACKTRACE) {
            return true;
        }
        self.predictable[(index & 15) as usize] != current_event
    }

    pub fn record_event(&mut self, index: i32, event: i32) {
        self.predictable[(index & 15) as usize] = event;
        self.event_sequence = self.event_sequence.wrapping_add(1);
    }

    /// `checkPlayerstateEvents` (external event + predictable-event queue).
    /// Mirrors `PlayerStateRuntime.checkPlayerstateEvents` in `player-state.ts`.
    pub fn check_playerstate_events<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current: &PlayerStateEventSnapshot,
        previous: &PlayerStateEventSnapshot,
    ) {
        if current.external_event != 0 && current.external_event != previous.external_event {
            host.entity_event(current.external_event, current.external_event_parm);
        }
        let start = current.event_sequence.wrapping_sub(2);
        let prev_start = previous.event_sequence.wrapping_sub(2);
        let mut index = start;
        while index != current.event_sequence {
            let slot = (index & 1) as usize;
            let is_new = index >= previous.event_sequence
                || (index > prev_start && current.events[slot] != previous.events[slot]);
            if is_new {
                let event = current.events[slot];
                let parm = current.event_parms[slot];
                host.entity_event(event, parm);
                self.predictable[(index & 15) as usize] = event;
                self.event_sequence = self.event_sequence.wrapping_add(1);
            }
            index = index.wrapping_add(1);
        }
    }

    /// `checkChangedPredictableEvents` (reconciliation after prediction).
    /// Mirrors `PlayerStateRuntime.checkChangedPredictableEvents` in
    /// `player-state.ts`.
    pub fn check_changed_predictable_events<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        ps: &PlayerStateEventSnapshot,
    ) {
        let start = ps.event_sequence.wrapping_sub(2);
        let mut index = start;
        while index != ps.event_sequence {
            if index >= self.event_sequence {
                index = index.wrapping_add(1);
                continue;
            }
            let window_floor = self.event_sequence.wrapping_sub(EVENT_BACKTRACE);
            if index > window_floor {
                let slot = (index & 1) as usize;
                if ps.events[slot] != self.predictable[(index & 15) as usize] {
                    let event = ps.events[slot];
                    let parm = ps.event_parms[slot];
                    host.entity_event(event, parm);
                    self.predictable[(index & 15) as usize] = event;
                    if host.show_miss() {
                        host.print("WARNING: changed predicted event\n");
                    }
                }
            }
            index = index.wrapping_add(1);
        }
    }

    /// `transitionPlayerState` glue: damage feedback, respawn bookkeeping,
    /// ammo check, and the entity-event dispatch. `current_viewheight` /
    /// `previous_viewheight` cover the duck delta; the snapshot covers the
    /// queue. Returns `true` when the viewheight changed (caller records
    /// `duckChange`/`duckTime` like TS).
    pub fn transition_player_state<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current: &PlayerStateEventSnapshot,
        previous: &PlayerStateEventSnapshot,
        current_damage_event: i32,
        previous_damage_event: i32,
        damage_yaw: i32,
        damage_pitch: i32,
        damage_count: i32,
        health: i32,
        server_time: i32,
        spawn_changed: bool,
        viewheight: i32,
        previous_viewheight: i32,
    ) -> bool {
        if current_damage_event != previous_damage_event && damage_count != 0 {
            self.damage_feedback(damage_yaw, damage_pitch, damage_count, health, server_time);
        }
        if spawn_changed {
            self.respawn(health);
        }
        self.check_playerstate_events(host, current, previous);
        viewheight != previous_viewheight
    }
}

/// Snapshot view of a `SourcePlayerState` queue (`externalEvent`,
/// `eventSequence`, `events[2]`, `eventParms[2]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerStateEventSnapshot {
    pub external_event: i32,
    pub external_event_parm: i32,
    pub event_sequence: i32,
    pub events: [i32; 2],
    pub event_parms: [i32; 2],
}

impl PlayerStateEventSnapshot {
    pub fn new(
        external_event: i32,
        external_event_parm: i32,
        event_sequence: i32,
        events: [i32; 2],
        event_parms: [i32; 2],
    ) -> Self {
        Self {
            external_event,
            external_event_parm,
            event_sequence,
            events,
            event_parms,
        }
    }
}

impl Default for PlayerStateEventSnapshot {
    fn default() -> Self {
        Self {
            external_event: 0,
            external_event_parm: 0,
            event_sequence: 0,
            events: [0, 0],
            event_parms: [0, 0],
        }
    }
}

fn angle_forward(pitch_degrees: f64, yaw_degrees: f64) -> [f64; 3] {
    // Source-local view basis: yaw around z, pitch around y.
    let yaw = f(f(pitch_degrees) * f(std::f64::consts::PI) / 180.0);
    let _ = yaw;
    let yr = f(f(yaw_degrees) * f(std::f64::consts::PI) / 180.0);
    let pr = f(f(pitch_degrees) * f(std::f64::consts::PI) / 180.0);
    [
        f(f(f(yr).cos()) * f(f(pr).cos())),
        f(f(f(yr).sin()) * f(f(pr).cos())),
        f(-f(f(pr).sin())),
    ]
}

#[cfg(test)]
mod q3_presentation_player_state_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(LOCAL_SOUND, 6);
        assert_eq!(ANNOUNCER, 7);
        assert_eq!(AMMO_SLOW_WEIGHT, 1000);
        assert_eq!(AMMO_FAST_WEIGHT, 200);
        assert_eq!(AMMO_SUFFICIENT, 5000);
        assert_eq!(KICK_DURATION, 500);
        assert_eq!(REWARD_STACK_CAP, 9);
        assert_eq!(RANK_TIE, 0x4000);
        assert_eq!(EVENT_BACKTRACE, 16);
    }

    #[test]
    fn ammo_and_kicks() {
        assert_eq!(ammo_score(&[(5, true)]), 5000);
        assert_eq!(ammo_score(&[(5, true), (0, false)]), 5000);
        assert_eq!(ammo_score(&[(4, true), (4, false)]), 4800);
        assert_eq!(ammo_score(&[]), 0);
        assert_eq!(damage_kick(10, 100), 5.0);
        assert_eq!(damage_kick(100, 100), 10.0);
        assert_eq!(damage_kick(1, 10), 5.0);
        assert_eq!(clamp_damage(2.5), 1.0);
        assert_eq!(clamp_damage(-2.5), -1.0);
        assert_eq!(clamp_damage(0.5), 0.5);
        assert_eq!(kick_end_time(1000), 1500);
        assert_eq!(attackee_packed(52, 256), (52, 1));
        assert!(high_armor_hit(51));
        assert!(!high_armor_hit(50));
        assert!(!reward_full(8));
        assert!(reward_full(9));
    }

    #[test]
    fn warnings() {
        assert_eq!(timelimit_msec(4, 10), 12 * 60000);
        assert_eq!(timelimit_msec(2, 10), 9 * 60000);
        assert_eq!(timelimit_msec(1, 10), 5 * 60000);
        assert_eq!(fraglimit_score(4, 20), 19);
        assert_eq!(fraglimit_score(2, 20), 18);
        assert_eq!(fraglimit_score(1, 20), 17);
    }
}
