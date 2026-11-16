// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 packet entity kernels. Pure core of
//! `src/content/q3/presentation/entities.ts` (cg_ents.c): channels, light
//! packing, missile directions, and item bob terms.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CHAN_ITEM: i32 = 4;
pub const CHAN_BODY: i32 = 5;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ITEM_SPRITE_RADIUS: f64 = 14.0;
pub const ITEM_BOB_BASE: f64 = 4.0;
pub const ITEM_BOB_SHIFT: f64 = 1000.0;
pub const ITEM_SCALE_BASE: f64 = 0.005;
pub const ITEM_SCALE_STEP: f64 = 0.00001;
pub const SPEAKER_FRAME_STEP: i32 = 100;
pub const SPEAKER_CLIENT_STEP: i32 = 100;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Missile direction: zero deltas fall back to +z.
pub fn missile_direction(delta: [f64; 3], length: f64) -> [f64; 3] {
    if length == 0.0 {
        [0.0, 0.0, 1.0]
    } else {
        [delta[0] / length, delta[1] / length, delta[2] / length]
    }
}

/// Constant-light radius from the packed light word.
pub fn light_radius(light: i32) -> i32 {
    ((light >> 24) & 255) * 4
}

/// Constant-light color channels from the packed light word.
pub fn light_color(light: i32) -> [i32; 3] {
    [light & 255, (light >> 8) & 255, (light >> 16) & 255]
}

/// Item bob scale for an entity number.
pub fn item_scale(entity_number: i32) -> f64 {
    f(ITEM_SCALE_BASE + f(f(entity_number as f64) * f(ITEM_SCALE_STEP)))
}

/// Item bob height offset at a time.
pub fn item_bob(time: i32, entity_number: i32) -> f64 {
    let scale = item_scale(entity_number);
    let phase = f(f((time.wrapping_add(1000)) as f64) * scale);
    f(ITEM_BOB_BASE + f(f(phase.cos()) * 4.0))
}

/// Mover adjustment valid mover range: (0, 1022).
pub fn mover_in_range(mover_num: i32) -> bool {
    mover_num > 0 && mover_num < ENTITYNUM_WORLD
}

/// Speaker reschedule: time + frame*100 plus clientNum*100*crandom.
pub fn speaker_misc_time(time: i32, frame: i32, client_num: i32, crandom: f64) -> i32 {
    let base = time.wrapping_add(frame.wrapping_mul(SPEAKER_FRAME_STEP));
    f(f(base as f64) + f(f(client_num.wrapping_mul(SPEAKER_CLIENT_STEP) as f64) * crandom)) as i32
}

// --- Live layer: PacketEntityPresenter ---
// Port of `PacketEntityPresenter` in `src/content/q3/presentation/entities.ts`:
// sound-position origin, lerp mode gating, light unpacking, speaker
// reschedule, item bob/scale, and the mover-adjust gate.

/// `PacketEntityImports` seam.
pub trait PacketHost {
    fn add_ref_entity(&mut self, kind: &str, number: i32);
    fn add_light(&mut self, origin: [f64; 3], radius: i32, color: [i32; 3]);
    fn add_loop_sound(&mut self, number: i32, origin: [f64; 3], sound: i32, speaker: bool);
    fn start_sound(&mut self, number: i32, channel: i32, sound: i32);
    fn random_integer(&mut self) -> i32;
    fn body_hidden(&self, number: i32) -> bool;
}

/// Presented entity kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentKind {
    General,
    Speaker,
    Item,
}

/// `PacketEntityPresenter` live state.
#[derive(Debug, Clone)]
pub struct PacketEntityPresenter {
    pub missionpack: bool,
    pub time: i32,
    pub snap_available: bool,
    pub predicted_client_num: i32,
}

impl PacketEntityPresenter {
    pub fn new(missionpack: bool, time: i32, snap_available: bool, predicted_client_num: i32) -> Self {
        Self {
            missionpack,
            time,
            snap_available,
            predicted_client_num,
        }
    }

    /// `setEntitySoundPosition` origin — inline-model midpoint for solid
    /// bmodels, otherwise the lerp origin.
    pub fn sound_origin(solid: i32, lerp_origin: [f64; 3], midpoint: [f64; 3]) -> [f64; 3] {
        if solid == SOLID_BMODEL {
            [
                f(lerp_origin[0] + midpoint[0]),
                f(lerp_origin[1] + midpoint[1]),
                f(lerp_origin[2] + midpoint[2]),
            ]
        } else {
            lerp_origin
        }
    }

    /// `calculateLerpPositions` snap gate — non-smooth clients below
    /// number 64 snap to interpolate trajectories.
    pub fn snap_to_interpolate(&self, smooth_clients: bool, number: i32) -> bool {
        !smooth_clients && number < 64
    }

    /// Interpolate eligibility — interpolate flag or linear-stop client.
    pub fn interpolate_eligible(&self, interpolate: bool, trajectory_kind: &str, number: i32) -> bool {
        interpolate && (trajectory_kind == "interpolate" || (trajectory_kind == "linear-stop" && number < 64))
    }

    /// `effects` light unpacking.
    pub fn light_pack(constant_light: i32) -> (i32, [i32; 3]) {
        (light_radius(constant_light), light_color(constant_light))
    }

    /// `effects` loop-sound gate.
    pub fn loop_sound_present(loop_sound: i32) -> bool {
        loop_sound != 0
    }

    /// `speaker` gate + reschedule.
    pub fn speaker_due(&self, client_num: i32, misc_time: i32) -> bool {
        client_num != 0 && self.time >= misc_time
    }

    /// Speaker reschedule from a unit random.
    pub fn speaker_reschedule(&self, frame: i32, client_num: i32, unit: f64) -> i32 {
        let crandom = f(2.0 * f(unit - 0.5));
        speaker_misc_time(self.time, frame, client_num, crandom)
    }

    /// Item presentation gate.
    pub fn item_present(modelindex: i32, item_count: i32, eflag_invisible: bool) -> Result<bool, String> {
        if modelindex >= item_count {
            return Err(format!("Bad item index {} on entity", modelindex));
        }
        if modelindex == 0 || eflag_invisible {
            return Ok(false);
        }
        Ok(true)
    }

    /// Full item bob scale for an entity.
    pub fn item_bob_height(&self, entity_number: i32) -> f64 {
        item_bob(self.time, entity_number)
    }

    /// Item spawn scale fraction (first 1000 ms).
    pub fn spawn_fraction(&self, misc_time: i32) -> Option<f64> {
        let msec = self.time.wrapping_sub(misc_time);
        if msec >= 0 && msec < 1000 {
            Some(f(f(msec as f64) / 1000.0))
        } else {
            None
        }
    }

    /// Mover-adjust gate.
    pub fn mover_adjusts(&self, ground_entity_num: i32, is_predicted: bool) -> bool {
        mover_in_range(ground_entity_num) && !is_predicted
    }

    /// `body` gate.
    pub fn body_open<H: PacketHost>(&self, host: &H, number: i32) -> bool {
        !host.body_hidden(number)
    }
}

#[cfg(test)]
mod q3_entities_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SOLID_BMODEL, 0xffffff);
        assert_eq!(CHAN_ITEM, 4);
        assert_eq!(CHAN_BODY, 5);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ITEM_SPRITE_RADIUS, 14.0);
    }

    #[test]
    fn packed() {
        assert_eq!(missile_direction([0.0, 0.0, 5.0], 5.0), [0.0, 0.0, 1.0]);
        assert_eq!(missile_direction([0.0, 0.0, 0.0], 0.0), [0.0, 0.0, 1.0]);
        assert_eq!(missile_direction([3.0, 4.0, 0.0], 5.0), [0.6, 0.8, 0.0]);
        let light: i32 = (50 << 24) | (30 << 16) | (20 << 8) | 10;
        assert_eq!(light_radius(light), 200);
        assert_eq!(light_color(light), [10, 20, 30]);
        assert!(mover_in_range(1));
        assert!(!mover_in_range(0));
        assert!(!mover_in_range(1022));
        assert_eq!(speaker_misc_time(1000, 2, 5, 0.0), 1200);
        assert_eq!(speaker_misc_time(1000, 0, 10, 1.0), 2000);
        let bob = item_bob(0, 0);
        assert!((0.0..=8.0).contains(&bob));
        assert_eq!(item_scale(0), f(0.005));
    }
}
