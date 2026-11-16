// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prediction kernels. Pure core of
//! `src/content/q3/presentation/prediction.ts` (cg_predict.c): command
//! ring, solid unpacking, and interpolation fractions.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | CONTENTS_BODY;
pub const CMD_RING: i32 = 64;
pub const BOX_MODEL_CAP: usize = 256;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Command ring slot for a command number.
pub fn command_slot(number: i32) -> usize {
    (number & 63) as usize
}

/// Oldest readable command number (numbers at or below are stale).
pub fn oldest_command(current: i32) -> i32 {
    current.wrapping_sub(CMD_RING)
}

/// Whether a command number is still readable.
pub fn command_readable(current: i32, number: i32) -> bool {
    number <= current && number > oldest_command(current)
}

/// Solid x extent: low byte.
pub fn solid_x(solid: i32) -> i32 {
    solid & 255
}

/// Solid z-down extent: second byte.
pub fn solid_zd(solid: i32) -> i32 {
    (solid >> 8) & 255
}

/// Solid z-up extent: third byte minus 32.
pub fn solid_zu(solid: i32) -> i32 {
    ((solid >> 16) & 255) - 32
}

/// Box model cache cleared once 256 models are held.
pub fn clear_box_cache(count: usize) -> bool {
    count >= BOX_MODEL_CAP
}

/// Interpolation fraction between snapshots.
pub fn interpolation_fraction(time: i32, from: i32, to: i32) -> f64 {
    let elapsed = time.wrapping_sub(from);
    let span = to.wrapping_sub(from);
    f(f(elapsed as f64) / f(span as f64))
}

/// Bob-cycle wrap: short forward cycles wrap by 256.
pub fn bob_cycle(b_previous: i32, b_next: i32) -> i32 {
    if b_next < b_previous {
        b_next.wrapping_add(256)
    } else {
        b_next
    }
}

// --- Live layer: ClientCommandHistory + PredictionRuntime ---
// Port of `ClientCommandHistory` / `PredictionRuntime` in
// `src/content/q3/presentation/prediction.ts`: the 64-slot command ring,
// box-model cache, and prediction gating over `PredictionHost`.

use std::collections::HashMap;

/// One predicted user command.
#[derive(Clone, Debug, PartialEq)]
pub struct PredCommand {
    pub server_time: i32,
    pub angles: [f64; 3],
    pub buttons: i32,
    pub weapon: i32,
    pub forward: i32,
    pub right: i32,
    pub up: i32,
}

impl Default for PredCommand {
    fn default() -> Self {
        Self {
            server_time: 0,
            angles: [0.0, 0.0, 0.0],
            buttons: 0,
            weapon: 0,
            forward: 0,
            right: 0,
            up: 0,
        }
    }
}

/// Prediction settings snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictionSettings {
    pub game_type: i32,
    pub dm_flags: i32,
    pub demo_playback: bool,
    pub no_predict: bool,
    pub synchronous_clients: bool,
    pub predict_items: bool,
    pub pmove_fixed: bool,
    pub pmove_msec: i32,
    pub ladders: bool,
    pub show_miss: i32,
}

/// `PredictionHost` seam (movement + item prediction + transition).
pub trait PredictionHost {
    fn move_player(
        &mut self,
        forward: i32,
        right: i32,
        up: i32,
        buttons: i32,
        mask: i32,
        msec: Option<i32>,
        no_footsteps: bool,
        ladders: bool,
        gauntlet_hit: bool,
    ) -> (i32, i32, i32);
    fn update_view_angles(&mut self, yaw: f64);
    fn predict_item(&mut self, entity_number: i32);
    fn transition_player_state(&mut self, pm_flags: i32) -> bool;
    fn warn(&mut self, text: &str);
    fn set_pmove_msec(&mut self, msec: i32);
}

/// `ClientCommandHistory` — the owned 64-slot CMD_BACKUP ring.
#[derive(Debug)]
pub struct ClientCommandHistory {
    ring: [PredCommand; CMD_RING as usize],
    number: i32,
}

impl Default for ClientCommandHistory {
    fn default() -> Self {
        Self {
            ring: std::array::from_fn(|_| PredCommand::default()),
            number: 0,
        }
    }
}

impl ClientCommandHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_number(&self) -> i32 {
        self.number
    }

    /// `append` — advance and store.
    pub fn append(&mut self, command: PredCommand) -> i32 {
        self.number = self.number.wrapping_add(1);
        self.ring[command_slot(self.number)] = command;
        self.number
    }

    /// `read` — bounds-checked copy.
    pub fn read(&self, number: i32) -> Result<Option<PredCommand>, String> {
        if number > self.number {
            return Err(format!("CL_GetUserCmd: {} >= {}", number, self.number));
        }
        if number <= oldest_command(self.number) {
            return Ok(None);
        }
        Ok(Some(self.ring[command_slot(number)].clone()))
    }

    /// Slot lookup for prediction (`requiredCommand` source).
    pub fn peek(&self, number: i32) -> Option<PredCommand> {
        if !command_readable(self.number, number) {
            return None;
        }
        Some(self.ring[command_slot(number)].clone())
    }
}

/// `PredictionRuntime` live state.
#[derive(Debug, Default)]
pub struct PredictionRuntime {
    pub time: i32,
    pub physics_time: i32,
    pub command: PredCommand,
    box_models: HashMap<i32, (i32, i32, i32)>,
    pub command_history: ClientCommandHistory,
}

impl PredictionRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `boxModel` cache — cleared once 256 solids are held.
    pub fn box_model(&mut self, solid: i32) -> (i32, i32, i32) {
        if let Some(&cached) = self.box_models.get(&solid) {
            return cached;
        }
        if clear_box_cache(self.box_models.len()) {
            self.box_models.clear();
        }
        let extents = (solid_x(solid), solid_zd(solid), solid_zu(solid));
        self.box_models.insert(solid, extents);
        extents
    }

    /// Box-model cache occupancy.
    pub fn box_model_count(&self) -> usize {
        self.box_models.len()
    }

    /// Whether prediction runs for these settings.
    pub fn should_predict(settings: &PredictionSettings) -> bool {
        !settings.demo_playback && !settings.no_predict && !settings.synchronous_clients
    }

    /// `interpolatePlayerState` teleport gate.
    pub fn teleport_gate(next_teleport: bool, next_available: bool, next_time: i32, prev_time: i32) -> bool {
        next_teleport || !next_available || next_time <= prev_time
    }

    /// Interpolation fraction between snapshots.
    pub fn fraction(&self, time: i32, from: i32, to: i32) -> f64 {
        interpolation_fraction(time, from, to)
    }

    /// Bob-cycle interpolation wrap.
    pub fn bob_interpolated(previous: i32, next: i32, fraction: f64) -> i32 {
        let cycle = bob_cycle(previous, next);
        (f(f(previous as f64) + f(fraction * f((cycle - previous) as f64)))) as i32
    }

    /// Item prediction gate (`touchItem` source).
    pub fn touch_item_allowed(
        settings: &PredictionSettings,
        touches: bool,
        already_touched: bool,
        grabbable: bool,
        missionpack: bool,
        game_type: i32,
        item_tag: i32,
        team: i32,
    ) -> bool {
        if !settings.predict_items || !touches || already_touched || !grabbable {
            return false;
        }
        const GT_CTF: i32 = 4;
        const GT_1FCTF: i32 = 5;
        const GT_HARVESTER: i32 = 7;
        const PW_NEUTRALFLAG: i32 = 9;
        const PW_REDFLAG: i32 = 7;
        const PW_BLUEFLAG: i32 = 8;
        const TEAM_RED: i32 = 1;
        const TEAM_BLUE: i32 = 2;
        if missionpack && game_type == GT_1FCTF && item_tag != PW_NEUTRALFLAG {
            return false;
        }
        if game_type == GT_CTF || (missionpack && game_type == GT_HARVESTER) {
            if (team == TEAM_RED && item_tag == PW_REDFLAG) || (team == TEAM_BLUE && item_tag == PW_BLUEFLAG) {
                return false;
            }
        }
        true
    }

    /// Pmove msec setting step (fixed override vs cvar value).
    pub fn pmove_msec(settings: &PredictionSettings) -> i32 {
        if settings.pmove_fixed {
            8
        } else {
            settings.pmove_msec
        }
    }
}

#[cfg(test)]
mod q3_prediction_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SOLID_BMODEL, 0xffffff);
        assert_eq!(CONTENTS_BODY, 0x2000000);
        assert_eq!(MASK_PLAYERSOLID, 1 | 0x10000 | 0x2000000);
        assert_eq!(CMD_RING, 64);
        assert_eq!(BOX_MODEL_CAP, 256);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
    }

    #[test]
    fn ring_and_solids() {
        assert_eq!(command_slot(0), 0);
        assert_eq!(command_slot(64), 0);
        assert_eq!(command_slot(65), 1);
        assert_eq!(oldest_command(100), 36);
        assert!(command_readable(100, 100));
        assert!(command_readable(100, 37));
        assert!(!command_readable(100, 36));
        assert!(!command_readable(100, 101));
        assert_eq!(solid_x(0x102030), 0x30);
        assert_eq!(solid_zd(0x102030), 0x20);
        assert_eq!(solid_zu(0x102030), 0x10 - 32);
        assert_eq!(solid_zu(0x102030), -16);
        assert!(!clear_box_cache(255));
        assert!(clear_box_cache(256));
        assert_eq!(interpolation_fraction(50, 0, 100), 0.5);
        assert_eq!(interpolation_fraction(0, 0, 100), 0.0);
        assert_eq!(bob_cycle(250, 10), 266);
        assert_eq!(bob_cycle(10, 250), 250);
    }
}
