// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 sphere kernels. Pure core of
//! `src/content/q2/missionpacks/spheres.ts`: dopple flags, lifetime,
//! chase speeds, and launch parameters.

/// Doppler flag: classic 0x100, rerelease 0x10000.
pub const DOPPLE_FLAG_CLASSIC: i32 = 0x100;
pub const DOPPLE_FLAG_RERELEASE: i32 = 0x10000;
/// Sphere lifetime.
pub const SPHERE_LIFETIME: f64 = 30.0;
/// Sphere chase speed.
pub const CHASE_SPEED: f64 = 500.0;
/// Sphere catch distance.
pub const CATCH_DISTANCE: f64 = 1.0;
/// Defender fire delay.
pub const DEFENDER_FIRE_DELAY: f64 = 0.4;
/// Sphere think interval.
pub const THINK_INTERVAL: f64 = 0.1;
/// Defender frame cycle cap.
pub const FRAME_CAP: i32 = 19;
/// Hunter yaw clamp.
pub const HUNTER_YAW_CLAMP: f64 = 40.0;
/// Sphere touch direct damage.
pub const TOUCH_DAMAGE: i32 = 10000;
/// Sphere touch radius damage.
pub const TOUCH_RADIUS: i32 = 512;
/// Sphere touch knockback.
pub const TOUCH_KNOCKBACK: i32 = 1;
/// Sphere touch radius knockback.
pub const TOUCH_RADIUS_KNOCKBACK: i32 = 256;
/// Sphere touch flags.
pub const TOUCH_FLAGS: i32 = 64;
/// Pain effects bits: vengeance 16, hunter 8|0x4000000.
pub const VENGEANCE_EFFECT: i32 = 16;
pub const HUNTER_EFFECT: i32 = 8 | 0x4000000;
/// Sphere camera owner flag.
pub const CAMERA_FLAG: i32 = 0x4000;
/// Sphere render flags.
pub const SPHERE_RENDER_FLAGS: i32 = 8 | 0x8000;
/// Sphere pain lifetime.
pub const PAIN_LIFETIME: f64 = 15.0;
/// Hunter camera range.
pub const HUNTER_CAMERA_RANGE: f64 = 192.0;
/// Vengeance angular velocity.
pub const VENGEANCE_ANGULAR: [f64; 3] = [30.0, 30.0, 0.0];

/// Doppler flag by edition.
pub fn dopple_flag(rerelease: bool) -> i32 {
    if rerelease {
        DOPPLE_FLAG_RERELEASE
    } else {
        DOPPLE_FLAG_CLASSIC
    }
}

/// Launch spawnflag by kind: defender 1, hunter 2, vengeance 4.
pub fn sphere_spawnflags(kind: &str, dopple: bool, rerelease: bool) -> i32 {
    let base = match kind {
        "defender" => 1,
        "hunter" => 2,
        _ => 4,
    };
    if dopple {
        base | dopple_flag(rerelease)
    } else {
        base
    }
}

/// Sphere model path.
pub fn sphere_model(kind: &str) -> String {
    let name = if kind == "vengeance" { "vengnce" } else { kind };
    format!("models/items/{name}/tris.md2")
}

/// Idle loop sound.
pub fn idle_sound(kind: &str) -> String {
    let prefix = match kind {
        "defender" => "d",
        "hunter" => "h",
        _ => "v",
    };
    format!("spheres/{prefix}_idle.wav")
}

/// Chase speed by distance: 500 beyond 500, distance/frame below 20,
/// else distance.
pub fn chase_speed(distance: f64, frame_seconds: f64) -> f64 {
    if distance > 500.0 {
        500.0
    } else if distance < 20.0 {
        distance / frame_seconds
    } else {
        distance
    }
}

/// Caught when within 1 unit.
pub fn caught(distance: f64) -> bool {
    distance <= CATCH_DISTANCE
}

/// Hunter yaw step: clamp(delta, -40, 40) after ±180 wrap.
pub fn hunter_yaw_delta(current: f64, ideal: f64) -> f64 {
    let mut delta = ideal - (((current % 360.0) + 360.0) % 360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    if delta < -180.0 {
        delta += 360.0;
    }
    delta.clamp(-HUNTER_YAW_CLAMP, HUNTER_YAW_CLAMP)
}

/// Defender frame cycle: ++frame, wrap past 19.
pub fn defender_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > FRAME_CAP {
        0
    } else {
        next
    }
}

/// Defender fire eligibility: enemy alive, delay due, sight clear.
pub fn defender_fires(enemy_alive: bool, delay: f64, now: f64, sight: bool) -> bool {
    enemy_alive && delay <= now && sight
}

// ---------------------------------------------------------------------------
// Live lifecycle (`spheres.ts`): think/touch/pain/die + launch dispatch.
// ---------------------------------------------------------------------------

/// Sphere callbacks.
pub const SPHERE_THINK_NAMES: &[&str] = &[
    "sphere_think_explode",
    "defender_think",
    "hunter_think",
    "vengeance_think",
];
pub const SPHERE_PAIN_NAMES: &[&str] = &["defender_pain", "hunter_pain", "vengeance_pain"];
pub const SPHERE_DIE_NAMES: &[&str] = &["sphere_explode", "sphere_if_idle_die"];
pub const SPHERE_TOUCH_NAMES: &[&str] = &["hunter_touch", "vengeance_touch"];
/// Sphere classnames + launch loops.
pub const SPHERE_CLASSNAME: &str = "sphere";
/// Launch lifetime (30s).
pub const LAUNCH_LIFETIME: f64 = 30.0;
/// Defender fire point z offset (+2) and blaster2 fire params (10 dmg, 1000 speed).
pub const DEFENDER_FIRE_Z: f64 = 2.0;
pub const DEFENDER_FIRE_DAMAGE: f64 = 10.0;
pub const DEFENDER_FIRE_SPEED: f64 = 1000.0;
/// Hunter camera range (192).
pub const CAMERA_RANGE: f64 = 192.0;

/// Sphere think name by kind.
pub fn sphere_think(kind: &str) -> Option<&'static str> {
    match kind {
        "defender" => Some("defender_think"),
        "hunter" => Some("hunter_think"),
        "vengeance" => Some("vengeance_think"),
        _ => None,
    }
}

/// Sphere pain activation (hunter/vengeance): arm the chase unless the owner
/// is alive and either is the attacker or is not the owner in a live sphere.
pub fn pain_arms(dopple: bool, owner_health: f64, attacker_is_owner: bool) -> bool {
    dopple || owner_health <= 0.0 || !attacker_is_owner
}

/// Fly altitude: owner max z + 4.
pub fn fly_height(owner: f64) -> f64 {
    owner + 4.0
}

#[cfg(test)]
mod q2_spheres_tests {
    use super::*;

    #[test]
    fn flags_and_models() {
        assert_eq!(dopple_flag(true), 0x10000);
        assert_eq!(dopple_flag(false), 0x100);
        assert_eq!(sphere_spawnflags("defender", false, false), 1);
        assert_eq!(sphere_spawnflags("hunter", false, false), 2);
        assert_eq!(sphere_spawnflags("vengeance", false, false), 4);
        assert_eq!(sphere_spawnflags("hunter", true, true), 2 | 0x10000);
        assert_eq!(sphere_model("vengeance"), "models/items/vengnce/tris.md2");
        assert_eq!(sphere_model("hunter"), "models/items/hunter/tris.md2");
        assert_eq!(idle_sound("defender"), "spheres/d_idle.wav");
        assert_eq!(idle_sound("vengeance"), "spheres/v_idle.wav");
        assert_eq!(SPHERE_RENDER_FLAGS, 0x8008);
    }

    #[test]
    fn motion() {
        assert_eq!(chase_speed(600.0, 0.1), 500.0);
        assert_eq!(chase_speed(10.0, 0.1), 100.0);
        assert_eq!(chase_speed(100.0, 0.1), 100.0);
        assert!(caught(1.0));
        assert!(!caught(2.0));
        assert_eq!(defender_frame(19), 0);
        assert_eq!(defender_frame(0), 1);
        assert!(defender_fires(true, 5.0, 6.0, true));
        assert!(!defender_fires(true, 7.0, 6.0, true));
        assert!(!defender_fires(false, 5.0, 6.0, true));
        assert_eq!(fly_height(100.0), 104.0);
        assert_eq!(hunter_yaw_delta(350.0, 10.0), 20.0);
        assert_eq!(hunter_yaw_delta(0.0, 100.0), 40.0);
        assert_eq!(TOUCH_DAMAGE, 10000);
        assert_eq!(HUNTER_EFFECT, 0x4000008);
        assert_eq!(PAIN_LIFETIME, 15.0);
    }
}
