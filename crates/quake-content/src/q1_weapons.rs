// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon constants. Port of the pure tables in
//! `src/content/q1/foundation/weapons.ts` (weapons.qc).

/// View model for a base weapon.
pub fn q1_weapon_model(weapon: &str) -> Option<&'static str> {
    Some(match weapon {
        "axe" => "progs/v_axe.mdl",
        "shotgun" => "progs/v_shot.mdl",
        "supershotgun" => "progs/v_shot2.mdl",
        "nailgun" => "progs/v_nail.mdl",
        "supernailgun" => "progs/v_nail2.mdl",
        "grenadelauncher" => "progs/v_rock.mdl",
        "rocketlauncher" => "progs/v_rock2.mdl",
        "lightning" => "progs/v_light.mdl",
        _ => return None,
    })
}

/// Default best-weapon order.
pub const BEST_WEAPON_ORDER: [&str; 6] = [
    "lightning",
    "supernailgun",
    "supershotgun",
    "nailgun",
    "shotgun",
    "axe",
];

/// Bullet source: forward 10 from origin, height fraction 0.7 of the bounds.
pub const BULLET_FORWARD: f64 = 10.0;
pub const BULLET_HEIGHT_FRACTION: f64 = 0.7;
pub const BULLET_RANGE: f64 = 2048.0;
/// Bullet damage per pellet.
pub const BULLET_DAMAGE: i32 = 4;

/// Projectile view model by kind.
pub fn projectile_model(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "rocket" => "progs/missile.mdl",
        "grenade" => "progs/grenade.mdl",
        "superspike" => "progs/s_spike.mdl",
        "spike" => "progs/spike.mdl",
        _ => return None,
    })
}

/// Projectile self-destruct delay (seconds): grenade fix 0.05, grenade 2.5,
/// rocket 5, spikes 6.
pub fn projectile_delay(kind: &str, grenade_fix: bool) -> f64 {
    if kind == "grenade" && grenade_fix {
        0.05
    } else {
        match kind {
            "grenade" => 2.5,
            "rocket" => 5.0,
            _ => 6.0,
        }
    }
}

/// Projectile pitch from velocity (view convention, negative looking up).
pub fn projectile_pitch(velocity: [f64; 3]) -> f64 {
    -velocity[2].atan2((velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt()) * 180.0
        / std::f64::consts::PI
}

/// Nail kinds use the spike model; rockets a missile.
pub fn projectile_entity(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "rocket" => "missile",
        "spike" | "superspike" => "spike",
        "grenade" => "grenade",
        _ => return None,
    })
}

#[cfg(test)]
mod weapon_tests {
    use super::*;

    #[test]
    fn model_cases() {
        assert_eq!(q1_weapon_model("axe"), Some("progs/v_axe.mdl"));
        assert_eq!(q1_weapon_model("lightning"), Some("progs/v_light.mdl"));
        assert_eq!(q1_weapon_model("nope"), None);
        assert_eq!(BEST_WEAPON_ORDER[0], "lightning");
        assert_eq!(projectile_model("rocket"), Some("progs/missile.mdl"));
        assert_eq!(projectile_model("superspike"), Some("progs/s_spike.mdl"));
        assert_eq!(projectile_entity("rocket"), Some("missile"));
        assert_eq!(projectile_entity("grenade"), Some("grenade"));
    }

    #[test]
    fn timing_cases() {
        assert!((projectile_delay("grenade", true) - 0.05).abs() < 1e-9);
        assert!((projectile_delay("grenade", false) - 2.5).abs() < 1e-9);
        assert!((projectile_delay("rocket", false) - 5.0).abs() < 1e-9);
        assert!((projectile_delay("spike", false) - 6.0).abs() < 1e-9);
        assert!((projectile_pitch([1.0, 0.0, 1.0]) + 45.0).abs() < 1e-6);
        assert!(projectile_pitch([1.0, 0.0, 0.0]).abs() < 1e-9);
        assert!((BULLET_FORWARD - 10.0).abs() < 1e-9);
        assert_eq!(BULLET_DAMAGE, 4);
    }
}
