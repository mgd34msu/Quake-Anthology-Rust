// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio geometry obstruction.
//! Port of `src/audio/geometry.ts` (`geometryTransmission`).
//!
//! Clear paths retain source gain. A solid boundary transmits half
//! amplitude, halving again per 64 units of estimated thickness.

use quake_contracts::math::Vec3;

use crate::realtime::AcousticEnvironment;

/// Maximum probe ray length (in Quake world units) for [`probe_acoustic_environment`].
pub const ACOUSTIC_PROBE_MAX_DISTANCE: f32 = 2048.0;

/// One trace hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioGeometryHit {
    pub fraction: f64,
    pub start_solid: bool,
    pub all_solid: bool,
}

/// Result of a single room-acoustics probe raycast used by [`probe_acoustic_environment`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AcousticProbeHit {
    /// Hit fraction in `[0.0, 1.0]` along the probe ray (`1.0` = no hit within max range).
    pub fraction: f32,
    /// `true` if the ray struck a sky surface or escaped into open sky.
    pub hit_sky: bool,
}

/// `geometryTransmission`: gain multiplier for a sound path.
pub fn geometry_transmission<F>(start: Vec3, end: Vec3, trace: F) -> f64
where
    F: Fn(Vec3, Vec3) -> AudioGeometryHit,
{
    let dx = (end.x - start.x) as f64;
    let dy = (end.y - start.y) as f64;
    let dz = (end.z - start.z) as f64;
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if distance == 0.0 {
        return 1.0;
    }
    let forward = trace(start, end);
    if forward.fraction == 1.0 && !forward.start_solid && !forward.all_solid {
        return 1.0;
    }
    let reverse = trace(end, start);
    let thickness = if forward.all_solid || reverse.all_solid {
        distance
    } else {
        let forward_part = if forward.start_solid {
            0.0
        } else {
            forward.fraction
        };
        let reverse_part = if reverse.start_solid {
            0.0
        } else {
            reverse.fraction
        };
        (distance * (1.0 - forward_part - reverse_part)).max(0.0)
    };
    0.5_f64.powf(1.0 + thickness / 64.0)
}

/// Convert a [`geometry_transmission`] raycast into a normalized low-pass occlusion amount
/// in `[0.0, 1.0]` (`0.0` = clear line of sight, `1.0` = heavily occluded behind solid walls).
pub fn geometry_occlusion_lpf<F>(start: Vec3, end: Vec3, trace: F) -> f32
where
    F: Fn(Vec3, Vec3) -> AudioGeometryHit,
{
    let transmission = geometry_transmission(start, end, trace) as f32;
    (1.0 - transmission).clamp(0.0, 1.0)
}

/// Eight unit probe directions: 6 cardinal axes (`+X, -X, +Y, -Y, +Z, -Z`) plus
/// 2 upper-hemisphere diagonals to reliably distinguish open sky from tall indoor rooms.
const ACOUSTIC_PROBE_DIRS: [[f32; 3]; 8] = [
    [1.0, 0.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, -1.0],
    [0.577_350_26, 0.577_350_26, 0.577_350_26],
    [-0.577_350_26, -0.577_350_26, 0.577_350_26],
];

/// Cast 8 probe rays from `origin` via `trace(start, end)` to classify the surrounding
/// room geometry into an [`AcousticEnvironment`]:
/// - Open sky (`>= 2` sky hits, or open upward ray in a wide exterior) -> [`AcousticEnvironment::ClassicDry`]
/// - Small corridor (mean wall distance `< 220` units) -> [`AcousticEnvironment::MetalCorridor`]
/// - Large stone hall (mean wall distance `220..560` units) -> [`AcousticEnvironment::StoneHall`]
/// - Enclosed cavern / large arena (mean wall distance `>= 560` units) -> [`AcousticEnvironment::Cavern`]
pub fn probe_acoustic_environment<F>(origin: Vec3, mut trace: F) -> AcousticEnvironment
where
    F: FnMut(Vec3, Vec3) -> AcousticProbeHit,
{
    let mut dist_sum = 0.0f32;
    let mut horiz_sum = 0.0f32;
    let mut sky_hits = 0u32;
    let mut up_open = false;

    for (idx, dir) in ACOUSTIC_PROBE_DIRS.iter().enumerate() {
        let end = Vec3 {
            x: origin.x + dir[0] * ACOUSTIC_PROBE_MAX_DISTANCE,
            y: origin.y + dir[1] * ACOUSTIC_PROBE_MAX_DISTANCE,
            z: origin.z + dir[2] * ACOUSTIC_PROBE_MAX_DISTANCE,
        };
        let hit = trace(origin, end);
        let frac = hit.fraction.clamp(0.0, 1.0);
        let dist = frac * ACOUSTIC_PROBE_MAX_DISTANCE;
        dist_sum += dist;
        if idx < 4 {
            horiz_sum += dist;
        }
        let is_upward = idx == 4 || idx >= 6;
        if hit.hit_sky || (is_upward && frac >= 0.999) {
            sky_hits += 1;
            if idx == 4 {
                up_open = true;
            }
        }
    }

    let avg_dist = dist_sum / (ACOUSTIC_PROBE_DIRS.len() as f32);
    let horiz_avg = horiz_sum * 0.25;

    if sky_hits >= 2 || (up_open && horiz_avg > 400.0) {
        AcousticEnvironment::ClassicDry
    } else if avg_dist < 220.0 {
        AcousticEnvironment::MetalCorridor
    } else if avg_dist < 560.0 {
        AcousticEnvironment::StoneHall
    } else {
        AcousticEnvironment::Cavern
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> Vec3 {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }

    #[test]
    fn probe_classifies_open_sky_as_classic_dry() {
        let env = probe_acoustic_environment(origin(), |start, end| {
            let dz = end.z - start.z;
            if dz > 100.0 {
                AcousticProbeHit {
                    fraction: 0.9,
                    hit_sky: true,
                }
            } else {
                AcousticProbeHit {
                    fraction: 0.2,
                    hit_sky: false,
                }
            }
        });
        assert_eq!(env, AcousticEnvironment::ClassicDry);
    }

    #[test]
    fn probe_classifies_small_corridor_hall_and_cavern() {
        let corridor = probe_acoustic_environment(origin(), |_, _| AcousticProbeHit {
            fraction: 120.0 / ACOUSTIC_PROBE_MAX_DISTANCE,
            hit_sky: false,
        });
        assert_eq!(corridor, AcousticEnvironment::MetalCorridor);

        let hall = probe_acoustic_environment(origin(), |_, _| AcousticProbeHit {
            fraction: 360.0 / ACOUSTIC_PROBE_MAX_DISTANCE,
            hit_sky: false,
        });
        assert_eq!(hall, AcousticEnvironment::StoneHall);

        let cavern = probe_acoustic_environment(origin(), |_, _| AcousticProbeHit {
            fraction: 750.0 / ACOUSTIC_PROBE_MAX_DISTANCE,
            hit_sky: false,
        });
        assert_eq!(cavern, AcousticEnvironment::Cavern);
    }

    #[test]
    fn geometry_occlusion_lpf_matches_clear_and_blocked_paths() {
        let a = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let b = Vec3 {
            x: 200.0,
            y: 0.0,
            z: 0.0,
        };
        let clear = geometry_occlusion_lpf(a, b, |_, _| AudioGeometryHit {
            fraction: 1.0,
            start_solid: false,
            all_solid: false,
        });
        assert_eq!(clear, 0.0);

        let blocked = geometry_occlusion_lpf(a, b, |_, _| AudioGeometryHit {
            fraction: 0.25,
            start_solid: false,
            all_solid: false,
        });
        assert!(
            blocked > 0.7,
            "thick wall must yield strong occlusion_lpf, got {blocked}"
        );
    }
}
