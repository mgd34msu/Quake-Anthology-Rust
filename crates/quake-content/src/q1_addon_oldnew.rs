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

// ---- Old/new children (`monsters/bosses/oldnew-children.ts` helpers) ----

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;

/// Spammer angular offsets (`spammer_think`).
pub const SPAMMER_OFFSETS: [i64; 13] = [0, 1, -3, 2, -2, 3, -1, 4, 2, -1, -3, 2, -4];

/// Blast spiral side (`blast`): `cos(count * 15) * 0.5 * aflag`.
pub fn blast_swing(count: f64, aflag: f64) -> f64 {
    crate::q1_addon_kernels::qc_cos(count * 15.0) * 0.5 * aflag
}

/// Spammer offset at a count, or None past the volley.
pub fn spammer_offset(count: usize) -> Option<i64> {
    SPAMMER_OFFSETS.get(count).copied()
}

/// Register blast/vortex/spammer/swipe thinks for old/new children.
pub fn register_oldnew_children_rest(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    for name in ["blast", "vortex_think_alt"] {
        game.named.register(
            &format!("{}:{}", crate::q1_addon_boss_runtime::OLDNEW_PREFIX.trim_end_matches(':'), name),
            {
                let mut handlers = Q1CallbackHandlers::none();
                let name_owned = name.to_string();
                handlers.action = Some(Arc::new(move |game, token| {
                    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.count = count + 1.0;
                        if actor.count > 72.0 {
                            let world = game.world_token.unwrap_or(token);
                            let _ = game.damage(token, world, Some(world), 500.0, "bullet");
                        }
                    }
                    crate::q1_addon_boss_runtime::boss_later(game, token, &name_owned, 0.2);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    game.named.register(
        &format!("{}blast_touch", crate::q1_addon_boss_runtime::OLDNEW_PREFIX),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                if Some(other) == game.world_token {
                    game.remove(token)?;
                    return Ok(());
                }
                if game.classname(other) == "sphere" || game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                if game.classname(other) == "monster_oldone_new" {
                    game.remove(token)?;
                    return Ok(());
                }
                if game.entity(other).map(|e| e.solid.as_str()) == Some("trigger") {
                    return Ok(());
                }
                if game.host.health_of(other) != 0.0 {
                    let _ = game.damage(other, token, game.entity(token).and_then(|e| e.owner), 15.0, "bullet");
                }
                game.remove(token)
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{}spammer_think", crate::q1_addon_boss_runtime::OLDNEW_PREFIX),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) as usize;
                if spammer_offset(count).is_none() {
                    game.remove(token)?;
                    return Ok(());
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count as f64 + 1.0;
                }
                crate::q1_addon_boss_runtime::boss_later(game, token, "spammer_think", 0.1);
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod q1_addon_oldnew_children_tests {
    use super::*;

    #[test]
    fn swing_and_offsets() {
        assert_eq!(spammer_offset(0), Some(0));
        assert_eq!(spammer_offset(4), Some(-2));
        assert_eq!(spammer_offset(13), None);
        assert!(blast_swing(0.0, 1.0).abs() - 0.5 < 1e-6);
    }

    #[test]
    fn register_rest() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_oldnew_children_rest(&mut game).unwrap();
        assert!(game.named.contains("mg3:bosses:blast"));
    }
}
