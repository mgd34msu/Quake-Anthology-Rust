// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon view pose + barrel + projectile role kernels. Pure core of
//! `src/content/q3/foundation/weapon-pose.ts` and `weapon-behavior.ts`.

/// Torso animation indices for weapon frames.
pub const TORSO_DROP: i32 = 22;
pub const TORSO_ATTACK: i32 = 23;
pub const TORSO_ATTACK2: i32 = 24;
/// Drop frame window.
pub const DROP_FRAMES: i32 = 9;
/// Attack frame window.
pub const ATTACK_FRAMES: i32 = 6;
/// Weapon hand grip origin (tag_weapon coordinates).
pub const HAND_GRIP_ORIGIN: [f64; 3] =
    [-2.9841071642362156, -0.7671715473899474, -2.208833547738882];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Weapon bob roll/yaw/pitch for a bob cycle.
pub fn weapon_bob(
    horizontal_speed: f64,
    bob_cycle: i32,
    bob_fraction_sine: f64,
) -> (f64, f64, f64) {
    let scale = if bob_cycle & 1 == 1 {
        -f(horizontal_speed)
    } else {
        f(horizontal_speed)
    };
    let roll = f(f(scale * f(bob_fraction_sine)) * f(0.005));
    let yaw = f(f(scale * f(bob_fraction_sine)) * f(0.01));
    let pitch = f(f(f(horizontal_speed) * f(bob_fraction_sine)) * f(0.005));
    (pitch, yaw, roll)
}

/// Land offset z for a time delta after landing.
pub fn land_offset(time_ms: i32, land_time: i32, land_change: f64) -> f64 {
    let delta = time_ms - land_time;
    if delta < 150 {
        f(f(f(land_change * f(0.25)) * f(delta as f64)) / 150.0)
    } else if delta < 450 {
        f(f(f(land_change * f(0.25)) * f((450 - delta) as f64)) / 300.0)
    } else {
        0.0
    }
}

/// Idle drift added to all view angles.
pub fn view_drift(horizontal_speed: f64, time_ms: i32) -> f64 {
    f(f(f(f(horizontal_speed) + 40.0) * f(f(f(time_ms as f64) * f(0.001)).sin())) * f(0.01))
}

/// Torso weapon frame: drop window maps to 6.., attack to 1.., else 0.
pub fn torso_weapon_frame(
    frame: i32,
    drop_first: i32,
    attack_first: i32,
    attack2_first: i32,
) -> i32 {
    if (drop_first..drop_first + DROP_FRAMES).contains(&frame) {
        return frame - drop_first + 6;
    }
    if (attack_first..attack_first + ATTACK_FRAMES).contains(&frame) {
        return frame - attack_first + 1;
    }
    if (attack2_first..attack2_first + ATTACK_FRAMES).contains(&frame) {
        return frame - attack2_first + 1;
    }
    0
}

/// Machinegun barrel step: spin up/down angle with delta capping.
pub fn barrel_step(
    angle: f64,
    spinning: bool,
    firing: bool,
    time_ms: i32,
    last_time: i32,
) -> (f64, bool) {
    let mut delta = time_ms - last_time;
    let next_angle = if spinning {
        f(angle + f(f(delta as f64) * f(0.9)))
    } else {
        if delta > 1000 {
            delta = 1000;
        }
        let speed = f(f(0.5) * f(f(0.9) + f(f((1000 - delta) as f64) / 1000.0)));
        f(angle + f(f(delta as f64) * speed))
    };
    let stopped = spinning && !firing;
    (next_angle, stopped)
}

// ---------------------------------------------------------------------------
// Live layer: Q3WeaponBarrel stateful struct.
// Ports `src/content/q3/foundation/weapon-pose.ts` (`Q3WeaponBarrel`):
// persistent time/angle/spinning + `step(time, firing)` with the
// `qvmAngleMod` snap when the firing edge changes.
// ---------------------------------------------------------------------------

/// Stateful barrel: machinegun spin angle with `qvmAngleMod` snap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3WeaponBarrel {
    time: i32,
    angle: f64,
    spinning: bool,
}

impl Default for Q3WeaponBarrel {
    fn default() -> Self {
        Self::new()
    }
}

impl Q3WeaponBarrel {
    pub fn new() -> Self {
        Self { time: 0, angle: 0.0, spinning: false }
    }

    /// `qvmAngleMod` (angle modulo 360, nonnegative, f-rounded).
    pub fn angle_mod(angle: f64) -> f64 {
        let mut a = f(angle % 360.0);
        if a < 0.0 {
            a = f(a + 360.0);
        }
        f(a)
    }

    /// `step(timeMilliseconds, firing)`: advance the spin and report
    /// whether the barrel just stopped (`spinning && !firing`).
    /// Returned angle is f-rounded; stored angle is `angleMod`.
    pub fn step(&mut self, time_ms: i32, firing: bool) -> (f64, bool) {
        let mut delta = time_ms - self.time;
        let angle = if self.spinning {
            f(self.angle + f(f(delta as f64) * f(0.9)))
        } else {
            if delta > 1000 {
                delta = 1000;
            }
            let speed = f(f(0.5) * f(f(0.9) + f(f((1000 - delta) as f64) / 1000.0)));
            f(self.angle + f(f(delta as f64) * speed))
        };
        let stopped = self.spinning && !firing;
        if self.spinning != firing {
            self.time = time_ms;
            self.angle = Self::angle_mod(angle);
            self.spinning = firing;
        }
        (angle, stopped)
    }

    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn spinning(&self) -> bool {
        self.spinning
    }

    pub fn time(&self) -> i32 {
        self.time
    }
}

/// Projectile role for a weapon number, if it launches one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectileRole {
    Grenade,
    Rocket,
    Plasma,
    Energy,
    Grapple,
    Nail,
}

/// Projectile role table (4/12 grenade, 5 rocket, 8 plasma, 9 energy,
/// 10 grapple, 11 nail).
pub fn projectile_role(weapon: i32) -> Option<ProjectileRole> {
    match weapon {
        4 | 12 => Some(ProjectileRole::Grenade),
        5 => Some(ProjectileRole::Rocket),
        8 => Some(ProjectileRole::Plasma),
        9 => Some(ProjectileRole::Energy),
        10 => Some(ProjectileRole::Grapple),
        11 => Some(ProjectileRole::Nail),
        _ => None,
    }
}

#[cfg(test)]
mod q3_weapon_pose_tests {
    use super::*;

    #[test]
    fn bob_and_land() {
        let (pitch, yaw, roll) = weapon_bob(100.0, 0, 1.0);
        assert_eq!(roll, f(100.0 * f(0.005)));
        assert_eq!(yaw, f(100.0 * f(0.01)));
        assert_eq!(pitch, f(100.0 * f(0.005)));
        let (pitch2, _, _) = weapon_bob(100.0, 1, 1.0);
        assert!(pitch2 > 0.0);
        assert_eq!(
            land_offset(100, 0, 40.0),
            f(f(f(40.0 * f(0.25)) * f(100.0)) / 150.0)
        );
        assert_eq!(
            land_offset(300, 0, 40.0),
            f(f(f(40.0 * f(0.25)) * f(150.0)) / 300.0)
        );
        assert_eq!(land_offset(500, 0, 40.0), 0.0);
        assert!(view_drift(10.0, 1000).abs() < 1.0);
        assert_eq!(HAND_GRIP_ORIGIN[0], -2.9841071642362156);
    }

    #[test]
    fn torso_and_roles() {
        assert_eq!(torso_weapon_frame(100, 100, 200, 300), 6);
        assert_eq!(torso_weapon_frame(108, 100, 200, 300), 14);
        assert_eq!(torso_weapon_frame(109, 100, 200, 300), 0);
        assert_eq!(torso_weapon_frame(200, 100, 200, 300), 1);
        assert_eq!(torso_weapon_frame(205, 100, 200, 300), 6);
        assert_eq!(torso_weapon_frame(304, 100, 200, 300), 5);
        assert_eq!(torso_weapon_frame(50, 100, 200, 300), 0);
        let (angle, stopped) = barrel_step(10.0, true, true, 200, 100);
        assert_eq!(angle, f(10.0 + f(100.0 * f(0.9))));
        assert!(!stopped);
        let (_, stopped2) = barrel_step(angle, true, false, 300, 200);
        assert!(stopped2);
        assert_eq!(projectile_role(4), Some(ProjectileRole::Grenade));
        assert_eq!(projectile_role(12), Some(ProjectileRole::Grenade));
        assert_eq!(projectile_role(5), Some(ProjectileRole::Rocket));
        assert_eq!(projectile_role(8), Some(ProjectileRole::Plasma));
        assert_eq!(projectile_role(9), Some(ProjectileRole::Energy));
        assert_eq!(projectile_role(10), Some(ProjectileRole::Grapple));
        assert_eq!(projectile_role(11), Some(ProjectileRole::Nail));
        assert_eq!(projectile_role(3), None);
    }
}
