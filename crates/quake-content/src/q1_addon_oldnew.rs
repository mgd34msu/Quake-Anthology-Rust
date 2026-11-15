// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon final-boss kernels. Pure core of
//! `src/content/q1/addons/monsters/bosses/oldnew.ts`,
//! `oldnew-projectiles.ts`, `final.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Old/new boss health.
pub const OLDNEW_HEALTH: usize = 12000;
/// Final boss health.
pub const FINAL_HEALTH: usize = 12000;
/// Phase thresholds.
pub const PHASE_THRESHOLDS: [f64; 3] = [0.75, 0.5, 0.25];
/// Next boss phase when health falls below the current phase's threshold.
pub fn boss_phase(phase: i32, health: f64, max_health: f64) -> i32 {
    let fraction = health / max_health;
    match phase {
        1 if fraction < 0.75 => 2,
        2 if fraction < 0.5 => 3,
        3 if fraction < 0.25 => 4,
        _ => phase,
    }
}
/// Autogun allowed: count <= phase+2 and skill+1.
pub fn autogun_allowed(count: i32, phase: i32, skill: i32) -> bool {
    count <= phase + 2 && skill != 0 && count <= skill + 1
}
/// Gib speed: 800 + (rand*2-1)*200.
pub fn gib_speed(rand: f64) -> f64 {
    800.0 + (rand * 2.0 - 1.0) * 200.0
}
/// Gib lifetime: 10 + rand*10.
pub fn gib_lifetime(rand: f64) -> f64 {
    10.0 + rand * 10.0
}
/// Projectile damage.
pub const BOSS_SHOT_DAMAGE: usize = 18;
/// Vortex damage.
pub const VORTEX_DAMAGE: usize = 50000;
/// Final idle face chance.
pub const FINAL_IDLE_CHANCE: f64 = 0.02;
/// Final spiral count.
pub const FINAL_SPIRAL_COUNT: usize = 50;
/// Spike speed ladder.
pub fn final_spike_speed(skill: i32) -> f64 {
    if skill > 2 {
        500.0
    } else if skill > 0 {
        450.0
    } else {
        400.0
    }
}
/// Spike count: floor(rand*6+0.5).
pub fn final_spike_count(rand: f64) -> i32 {
    (rand * 6.0 + 0.5).floor() as i32
}
/// Bullet count by skill.
pub fn final_bullet_count(skill: i32) -> usize {
    match skill {
        0 => 4,
        1 => 8,
        3 => 15,
        _ => 11,
    }
}
/// Damage roll: (r1+r2+r3)*40.
pub fn final_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    f((r1 + r2 + r3) * 40.0)
}

#[cfg(test)]
mod q1_addon_oldnew_tests {
    use super::*;

    #[test]
    fn oldnew() {
        assert_eq!(OLDNEW_HEALTH, 12000);
        assert_eq!(FINAL_HEALTH, 12000);
        assert_eq!(PHASE_THRESHOLDS, [0.75, 0.5, 0.25]);
        assert_eq!(boss_phase(1, 10000.0, 12000.0), 1);
        assert_eq!(boss_phase(1, 8000.0, 12000.0), 2);
        assert_eq!(boss_phase(2, 5000.0, 12000.0), 3);
        assert_eq!(boss_phase(3, 100.0, 12000.0), 4);
        assert_eq!(boss_phase(3, 8000.0, 12000.0), 3);
        assert!(autogun_allowed(3, 1, 2));
        assert!(!autogun_allowed(4, 1, 2));
        assert!(!autogun_allowed(1, 5, 0));
        assert!(!autogun_allowed(3, 5, 1));
        assert_eq!(gib_speed(0.5), 800.0);
        assert_eq!(gib_speed(1.0), 1000.0);
        assert_eq!(gib_lifetime(0.0), 10.0);
        assert_eq!(BOSS_SHOT_DAMAGE, 18);
        assert_eq!(VORTEX_DAMAGE, 50000);
    }

    #[test]
    fn final_boss() {
        assert_eq!(FINAL_IDLE_CHANCE, 0.02);
        assert_eq!(FINAL_SPIRAL_COUNT, 50);
        assert_eq!(final_spike_speed(3), 500.0);
        assert_eq!(final_spike_speed(1), 450.0);
        assert_eq!(final_spike_speed(0), 400.0);
        assert_eq!(final_spike_count(0.0), 0);
        assert_eq!(final_spike_count(0.99), 6);
        assert_eq!(final_bullet_count(0), 4);
        assert_eq!(final_bullet_count(1), 8);
        assert_eq!(final_bullet_count(2), 11);
        assert_eq!(final_bullet_count(3), 15);
        assert_eq!(final_damage(1.0, 1.0, 1.0), 120.0);
    }
}
