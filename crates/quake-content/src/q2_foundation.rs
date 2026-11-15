// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation bits: angular motion, actor checkpoints, effect resources.
//! Port of `src/content/q2/foundation/angular-motion.ts`, `checkpoint.ts`,
//! `effect-resources.ts` (host think-callback wiring stays in the host).

/// Saved actor id: (slot, generation).
pub type SavedActor = (i32, i32);

/// Save an actor id (None stays None).
pub fn save_actor(actor: Option<SavedActor>) -> Option<SavedActor> {
    actor
}

/// Resolve a saved actor against a live generation table: 0 gen = unknown.
/// The host owns the table; this is the pure lookup shape.
pub fn restore_actor(table: &[(SavedActor, i32)], saved: SavedActor) -> Option<&SavedActor> {
    table
        .iter()
        .find(|(id, gen)| *id == saved && *gen == saved.1)
        .map(|(id, _)| id)
}

/// Angular move begin: ramped speed, travel time, angular velocity, and the
/// schedule delay (full-speed: floor ticks; ramp: one frame).
/// Returns None when the move finishes immediately (time < frame).
pub fn angular_begin(
    delta: [f64; 3],
    speed: f64,
    entity_speed: f64,
    accel: f64,
    frame: f64,
) -> Option<(f64, [f64; 3], f64)> {
    let speed = if speed < entity_speed {
        entity_speed.min(speed + accel)
    } else {
        speed
    };
    let length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let time = length / speed;
    if time < frame {
        return None;
    }
    let omega = [delta[0] / time, delta[1] / time, delta[2] / time];
    let delay = if speed >= entity_speed {
        (time / frame).floor() * frame
    } else {
        frame
    };
    Some((time, omega, delay))
}

/// Rerelease angular moves start at speed 0 when accel differs from speed.
pub fn angular_start_speed(rerelease: bool, entity_speed: f64, accel: f64) -> f64 {
    if rerelease && accel != entity_speed {
        0.0
    } else {
        entity_speed
    }
}

/// Final angular velocity: delta / frame seconds.
pub fn angular_final_velocity(delta: [f64; 3], frame: f64) -> [f64; 3] {
    [delta[0] / frame, delta[1] / frame, delta[2] / frame]
}

/// Q2 transient effect models (CL_RegisterTEntModels).
pub const Q2_TRANSIENT_MODELS: [(&str, &str); 8] = [
    ("cable", "models/ctf/segment/tris.md2"),
    ("parasite", "models/monsters/parasite/segment/tris.md2"),
    ("explosion", "models/objects/explode/tris.md2"),
    ("flash", "models/objects/flash/tris.md2"),
    ("rocketExplosion", "models/objects/r_explode/tris.md2"),
    ("smoke", "models/objects/smoke/tris.md2"),
    ("lightning", "models/proj/lightning/tris.md2"),
    ("bfgExplosion", "sprites/s_bfg2.sp2"),
];

/// Q2 transient effect sounds (CL_RegisterTEntSounds).
pub const Q2_TRANSIENT_SOUNDS: &[&str] = &[
    "world/ric1.wav",
    "world/ric2.wav",
    "world/ric3.wav",
    "weapons/lashit.wav",
    "world/spark5.wav",
    "world/spark6.wav",
    "world/spark7.wav",
    "weapons/railgf1a.wav",
    "weapons/rocklx1a.wav",
    "weapons/grenlx1a.wav",
    "weapons/xpld_wat.wav",
    "player/land1.wav",
    "player/fall2.wav",
    "player/fall1.wav",
];

/// Rogue (mission pack) transient sounds.
pub const Q2_ROGUE_TRANSIENT_SOUNDS: &[&str] = &["weapons/tesla.wav", "weapons/disrupthit.wav"];

/// Model for a transient name, None for unknown.
pub fn transient_model(name: &str) -> Option<&'static str> {
    Q2_TRANSIENT_MODELS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

#[cfg(test)]
mod foundation_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn actor_cases() {
        assert_eq!(save_actor(None), None);
        assert_eq!(save_actor(Some((3, 1))), Some((3, 1)));
        let table = [((1, 2), 2), ((3, 1), 1)];
        assert_eq!(restore_actor(&table, (3, 1)), Some(&(3, 1)));
        assert_eq!(restore_actor(&table, (3, 2)), None);
        assert_eq!(restore_actor(&table, (9, 1)), None);
    }

    #[test]
    fn angular_cases() {
        // full speed: time 100/100=1s, delay floor(1/0.1)*0.1 = 1.0
        let (time, omega, delay) =
            angular_begin([100.0, 0.0, 0.0], 100.0, 100.0, 10.0, 0.1).unwrap();
        assert!(near(time, 1.0) && near(omega[0], 100.0) && near(delay, 1.0));
        // ramping: speed 10 -> 20, time 5s, one-frame delay
        let (time, _, delay) = angular_begin([100.0, 0.0, 0.0], 10.0, 100.0, 10.0, 0.1).unwrap();
        assert!(near(time, 5.0) && near(delay, 0.1));
        // tiny move: done immediately
        assert_eq!(
            angular_begin([0.001, 0.0, 0.0], 100.0, 100.0, 10.0, 0.1),
            None
        );
        assert!(near(angular_start_speed(true, 100.0, 10.0), 0.0));
        assert!(near(angular_start_speed(false, 100.0, 10.0), 100.0));
        assert!(near(angular_start_speed(true, 100.0, 100.0), 100.0));
        let v = angular_final_velocity([10.0, -20.0, 30.0], 0.1);
        assert!(near(v[0], 100.0) && near(v[1], -200.0) && near(v[2], 300.0));
    }

    #[test]
    fn resource_cases() {
        assert_eq!(
            transient_model("smoke"),
            Some("models/objects/smoke/tris.md2")
        );
        assert_eq!(transient_model("bfgExplosion"), Some("sprites/s_bfg2.sp2"));
        assert_eq!(transient_model("nope"), None);
        assert_eq!(Q2_TRANSIENT_SOUNDS.len(), 14);
        assert_eq!(Q2_ROGUE_TRANSIENT_SOUNDS.len(), 2);
    }
}
