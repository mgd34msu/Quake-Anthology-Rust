// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 projectile kernels. Pure core of
//! `src/content/q1/base/projectiles.ts`.

/// Gib angular speed.
pub const GIB_ANGULAR: f64 = 600.0;
/// Meat spray z lift: 250 + 50*rand.
pub const MEAT_LIFT: f64 = 250.0;
/// Head bounds.
pub const HEAD_BOUNDS: [f64; 6] = [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0];
/// Backpack movement flag.
pub const BACKPACK_FLAG: i32 = 256;

/// Gib velocity scale: damage > -50 -> 0.7, > -200 -> 2, else 10.
pub fn gib_scale(damage: f64) -> f64 {
    if damage > -50.0 {
        0.7
    } else if damage > -200.0 {
        2.0
    } else {
        10.0
    }
}
/// Meat spray z velocity.
pub fn meat_z(velocity_z: f64, rand: f64) -> f64 {
    velocity_z + MEAT_LIFT + 50.0 * rand
}
/// Backpack weapons: (weapon, classic, localized).
pub const BACKPACK_WEAPONS: [(&str, &str, &str); 11] = [
    ("axe", "Axe", "$qc_axe"),
    ("shotgun", "Shotgun", "$qc_shotgun"),
    (
        "supershotgun",
        "Double-barrelled Shotgun",
        "$qc_double_shotgun",
    ),
    ("nailgun", "Nailgun", "$qc_nailgun"),
    ("supernailgun", "Super Nailgun", "$qc_super_nailgun"),
    (
        "grenadelauncher",
        "Grenade Launcher",
        "$qc_grenade_launcher",
    ),
    ("rocketlauncher", "Rocket Launcher", "$qc_rocket_launcher"),
    ("lightning", "Thunderbolt", "$qc_thunderbolt"),
    ("hipnotic:laser", "Laser Cannon", "$qc_laser_cannon"),
    ("hipnotic:proximity", "Proximity Gun", "$qc_prox_gun"),
    ("hipnotic:mjolnir", "Mjolnir", "$qc_mjolnir"),
];
/// Backpack display name.
pub fn backpack_name(weapon: &str) -> Option<(&'static str, &'static str)> {
    BACKPACK_WEAPONS
        .iter()
        .find(|entry| entry.0 == weapon)
        .map(|entry| (entry.1, entry.2))
}
/// Drop empty check.
pub fn backpack_empty(
    shells: usize,
    nails: usize,
    rockets: usize,
    cells: usize,
    extra: usize,
) -> bool {
    shells + nails + rockets + cells + extra == 0
}

/// `damageVelocity` vector: the +/-100 base scaled by the damage tier.
pub fn damage_velocity(rand_x: f64, rand_y: f64, rand_z: f64, damage: f64) -> [f64; 3] {
    let scale = gib_scale(damage);
    [
        100.0 * (rand_x * 2.0 - 1.0) * scale,
        100.0 * (rand_y * 2.0 - 1.0) * scale,
        (200.0 + 100.0 * rand_z) * scale,
    ]
}

/// `throwGib` lifetime: 10 + rand * 10.
pub fn gib_lifetime(rand: f64) -> f64 {
    10.0 + rand * 10.0
}

/// `throwGib` spin: rand * 600 per axis.
pub fn gib_angular(rand: f64) -> f64 {
    rand * GIB_ANGULAR
}

/// `throwHead` spin: (rand * 2 - 1) * 600 on yaw.
pub fn head_angular_y(rand: f64) -> f64 {
    (rand * 2.0 - 1.0) * 600.0
}

/// `throwHead` origin drop.
pub const HEAD_ORIGIN_DZ: f64 = -24.0;

/// `spawnMeatSpray` spin and lifetime.
pub const MEAT_SPRAY_ANGULAR: [f64; 3] = [3000.0, 1000.0, 2000.0];
pub const MEAT_SPRAY_LIFETIME: f64 = 1.0;

/// `backpackMessage` rogue extra names: (classic, localized).
pub fn backpack_extra_name(item: &str) -> Option<(&'static str, &'static str)> {
    match item {
        "rogue:ammo/lava-nails" => Some(("lava nails", "$qc_backpack_lava_nails")),
        "rogue:ammo/multi-rockets" => Some(("multi rockets", "$qc_backpack_multi_rockets")),
        "rogue:ammo/plasma" => Some(("plasma balls", "$qc_backpack_plasma_balls")),
        _ => None,
    }
}

/// `backpackMessage` ammo entries: (classic, localized, count).
pub fn backpack_ammo_entries(
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
    extra: &[(&str, i64)],
) -> Vec<(&'static str, &'static str, i64)> {
    let mut entries = vec![
        ("shells", "$qc_backpack_shells", shells),
        ("nails", "$qc_backpack_nails", nails),
        ("rockets", "$qc_backpack_rockets", rockets),
        ("cells", "$qc_backpack_cells", cells),
    ];
    for (item, count) in extra {
        if let Some((classic, localized)) = backpack_extra_name(item) {
            entries.push((classic, localized, *count));
        }
    }
    entries
}

/// `backpackMessage` classic edition: `You get ...` with the new weapon first.
pub fn backpack_classic(
    weapon: Option<&str>,
    new_weapon: bool,
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
    extra: &[(&str, i64)],
) -> String {
    let mut items: Vec<String> = Vec::new();
    if new_weapon {
        if let Some(name) = weapon {
            if let Some((classic, _)) = backpack_name(name) {
                items.push(format!("the {}", classic));
            }
        }
    }
    for (classic, _, count) in backpack_ammo_entries(shells, nails, rockets, cells, extra) {
        if count > 0 {
            items.push(format!("{} {}", count, classic));
        }
    }
    format!("You get {}", items.join(", "))
}

/// `backpackMessage` rerelease parts: a got-prefix plus comma-joined items
/// (weapon without a count, ammo with its count).
pub fn backpack_rerelease_parts(
    weapon: Option<&str>,
    new_weapon: bool,
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
    extra: &[(&str, i64)],
) -> Vec<(String, Option<i64>)> {
    let mut items: Vec<(String, Option<i64>)> = Vec::new();
    if new_weapon {
        if let Some(name) = weapon {
            if let Some((_, localized)) = backpack_name(name) {
                items.push((localized.to_string(), None));
            }
        }
    }
    for (_, localized, count) in backpack_ammo_entries(shells, nails, rockets, cells, extra) {
        if count > 0 {
            items.push((localized.to_string(), Some(count)));
        }
    }
    let mut parts: Vec<(String, Option<i64>)> = vec![("$qc_backpack_got".to_string(), None)];
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            parts.push((", ".to_string(), None));
        }
        parts.push(item);
    }
    parts
}

/// Rerelease ammo floors: (shells, nails, rockets, cells) by weapon family.
pub fn backpack_floor(weapon: Option<&str>, rerelease: bool) -> [i64; 4] {
    let weapon = weapon.unwrap_or("");
    let shells = if rerelease && (weapon == "shotgun" || weapon == "supershotgun") { 5 } else { 0 };
    let nails = if rerelease && (weapon == "nailgun" || weapon == "supernailgun") { 20 } else { 0 };
    let rockets = if rerelease && (weapon == "rocketlauncher" || weapon == "grenadelauncher") { 5 } else { 0 };
    let cells = if rerelease && weapon == "lightning" { 15 } else { 0 };
    [shells, nails, rockets, cells]
}

/// `dropBackpack` dropped counts: the request raised to the rerelease floor.
pub fn backpack_dropped(
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
    weapon: Option<&str>,
    rerelease: bool,
) -> [i64; 4] {
    let floor = backpack_floor(weapon, rerelease);
    [
        shells.max(floor[0]),
        nails.max(floor[1]),
        rockets.max(floor[2]),
        cells.max(floor[3]),
    ]
}

/// `dropBackpack` launch velocity: (-100+200r, -100+200r, 300).
pub fn backpack_launch_velocity(rand_x: f64, rand_y: f64) -> [f64; 3] {
    [-100.0 + 200.0 * rand_x, -100.0 + 200.0 * rand_y, 300.0]
}

/// `dropBackpack` spawn origin: 24 down.
pub fn backpack_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + HEAD_ORIGIN_DZ]
}

/// `backpackTouch` autoSwitch "always" gate: classic non-deathmatch without a rank pin.
pub fn backpack_always(classic: bool, deathmatch: i64, selection_is_rank: bool) -> bool {
    !selection_is_rank && classic && deathmatch == 0
}

/// `backpackTouch` underwater-lightning block.
pub fn backpack_underwater(
    always: bool,
    player_present: bool,
    avoid_flag: bool,
    water_level: i64,
    is_lightning: bool,
) -> bool {
    !always && player_present && avoid_flag && water_level != 0 && is_lightning
}

/// `backpackTouch` cargo selection: never / always / better.
pub fn backpack_pickup_selection(auto_switch: bool, underwater: bool, always: bool) -> &'static str {
    if !auto_switch || underwater {
        "never"
    } else if always {
        "always"
    } else {
        "better"
    }
}

/// `backpackTouch` owner re-pickup window: nextThink - time > 120 - delay.
pub fn backpack_owner_blocked(next_think: f64, time: f64, owner_delay: f64) -> bool {
    next_think - time > 120.0 - owner_delay
}

/// Laser hit point: 8 units back along the velocity.
pub const LASER_HIT_BACK: f64 = 8.0;

/// `laserTouch` hit point: origin minus the normalized velocity * 8.
pub fn laser_hit_point(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    let magnitude = (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    if magnitude == 0.0 {
        origin
    } else {
        [
            origin[0] - velocity[0] / magnitude * LASER_HIT_BACK,
            origin[1] - velocity[1] / magnitude * LASER_HIT_BACK,
            origin[2] - velocity[2] / magnitude * LASER_HIT_BACK,
        ]
    }
}

/// `spriteExplosion` model and lifetime.
pub const SPRITE_EXPLOSION_MODEL: &str = "progs/s_explod.spr";
pub const SPRITE_EXPLOSION_DELAY: f64 = 0.1;

/// Ogre grenade: flat 600 plus 200 up; the nightmare corner flags move z
/// toward 300 or 100 and kick along the right axis.
pub fn ogre_grenade_velocity(
    direction: [f64; 3],
    bloody: bool,
    projectiles: i32,
    boost: f64,
    distance: f64,
    rand_z: f64,
    right: [f64; 3],
    rand_right: f64,
) -> [f64; 3] {
    let mut velocity = [direction[0] * 600.0, direction[1] * 600.0, 200.0];
    if bloody && projectiles == 1 {
        if boost > 30.0 || distance > 500.0 {
            velocity[2] = 300.0 + (rand_z * 2.0 - 1.0) * 50.0;
        } else if boost < -30.0 || distance < 100.0 {
            velocity[2] = 100.0 + (rand_z * 2.0 - 1.0) * 25.0;
        }
        let kick = (rand_right * 2.0 - 1.0) * 64.0;
        velocity[0] += right[0] * kick;
        velocity[1] += right[1] * kick;
        velocity[2] += right[2] * kick;
    }
    velocity
}

/// Ogre grenade tuning.
pub const OGRE_GRENADE_SPEED: f64 = 600.0;
pub const OGRE_GRENADE_Z: f64 = 200.0;
pub const OGRE_GRENADE_RADIUS: usize = 40;
pub const OGRE_GRENADE_LIFE: f64 = 2.5;
pub const OGRE_GRENADE_ANGULAR: f64 = 300.0;

/// Zombie grenade spawn origin: monster origin plus frame offset (z = oz - 24).
pub fn zombie_grenade_origin(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    offset: [f64; 3],
) -> [f64; 3] {
    [
        origin[0] + forward[0] * offset[0] + right[0] * offset[1] + up[0] * (offset[2] - 24.0),
        origin[1] + forward[1] * offset[0] + right[1] * offset[1] + up[1] * (offset[2] - 24.0),
        origin[2] + forward[2] * offset[0] + right[2] * offset[1] + up[2] * (offset[2] - 24.0),
    ]
}

/// Zombie grenade speed: flat 600 plus 200 up.
pub fn zombie_grenade_velocity(direction: [f64; 3]) -> [f64; 3] {
    [direction[0] * 600.0, direction[1] * 600.0, 200.0]
}

/// Zombie grenade tuning.
pub const ZOMBIE_GRENADE_DAMAGE: usize = 10;
pub const ZOMBIE_GRENADE_LIFE: f64 = 2.5;
pub const ZOMBIE_GRENADE_ANGULAR: [f64; 3] = [3000.0, 1000.0, 2000.0];

/// Vore ball: spawns 10 up, aimed 10 up, at 400.
pub const VORE_BALL_SPEED: f64 = 400.0;
pub const VORE_BALL_UP: f64 = 10.0;
pub const VORE_BALL_ANGULAR: f64 = 300.0;
pub const VORE_BALL_ZOMBIE_DAMAGE: usize = 110;
pub const VORE_BALL_RADIUS: usize = 40;

/// `launchVoreBall` spawn origin.
pub fn vor_ball_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + VORE_BALL_UP]
}

/// `launchVoreBall` direction: target raised 10, normalized.
pub fn vor_ball_direction(target: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    let dx = target[0] - origin[0];
    let dy = target[1] - origin[1];
    let dz = (target[2] + VORE_BALL_UP) - origin[2];
    let magnitude = (dx * dx + dy * dy + dz * dz).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [dx / magnitude, dy / magnitude, dz / magnitude]
    }
}

/// `launchVoreBall` first homing delay: max(0.1, distance * 0.002).
pub fn vor_ball_delay(distance: f64) -> f64 {
    (distance * 0.002).max(0.1)
}

/// `castLightning` tuning: 600 range, 10 damage, 40 blood.
pub const LIGHTNING_RANGE: f64 = 600.0;
pub const LIGHTNING_DAMAGE: usize = 10;
pub const LIGHTNING_BLOOD: usize = 40;

/// `castLightning` muzzle: 40 up.
pub fn lightning_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 40.0]
}

/// `castLightning` aim point: target raised 16.
pub fn lightning_target(target: [f64; 3]) -> [f64; 3] {
    [target[0], target[1], target[2] + 16.0]
}

/// `castLightning` side vector: -dy*16 on both x and y (TS quirk preserved).
pub fn lightning_side(delta: [f64; 3]) -> [f64; 3] {
    [-delta[1] * 16.0, -delta[1] * 16.0, 0.0]
}

/// `dropBackpack` pack lifetime.
pub const BACKPACK_LIFETIME: f64 = 120.0;

/// `laserTouch` blood spray size.
pub const LASER_BLOOD: usize = 15;

/// `voreHome` re-aim interval.
pub const VORE_HOME_DELAY: f64 = 0.2;

/// `backpackTouch` default autoSwitch: classic always switches; otherwise
/// "always" settings or a new weapon to a new owner.
pub fn backpack_autoswitch(classic: bool, always: bool, new_only: bool, owned: bool) -> bool {
    classic || always || (new_only && !owned)
}

#[cfg(test)]
mod q1_projectiles_tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(gib_scale(0.0), 0.7);
        assert_eq!(gib_scale(-49.0), 0.7);
        assert_eq!(gib_scale(-51.0), 2.0);
        assert_eq!(gib_scale(-201.0), 10.0);
        assert_eq!(meat_z(100.0, 0.5), 375.0);
        assert_eq!(GIB_ANGULAR, 600.0);
        assert_eq!(HEAD_BOUNDS, [-16.0, -16.0, 0.0, 16.0, 16.0, 56.0]);
        assert_eq!(BACKPACK_FLAG, 256);
    }

    #[test]
    fn backpack() {
        assert_eq!(BACKPACK_WEAPONS.len(), 11);
        assert_eq!(
            backpack_name("lightning"),
            Some(("Thunderbolt", "$qc_thunderbolt"))
        );
        assert_eq!(
            backpack_name("hipnotic:mjolnir"),
            Some(("Mjolnir", "$qc_mjolnir"))
        );
        assert_eq!(backpack_name("missing"), None);
        assert!(backpack_empty(0, 0, 0, 0, 0));
        assert!(!backpack_empty(1, 0, 0, 0, 0));
        assert!(!backpack_empty(0, 0, 0, 0, 5));
    }

    #[test]
    fn gib_vectors() {
        assert_eq!(gib_scale(-50.0), 2.0);
        assert_eq!(gib_scale(-200.0), 10.0);
        assert_eq!(damage_velocity(0.5, 1.0, 0.0, 0.0), [0.0, 70.0, 140.0]);
        assert_eq!(damage_velocity(0.5, 0.5, 0.5, -100.0), [0.0, 0.0, 500.0]);
        assert_eq!(gib_lifetime(0.5), 15.0);
        assert_eq!(gib_angular(0.5), 300.0);
        assert_eq!(head_angular_y(0.0), -600.0);
        assert_eq!(head_angular_y(1.0), 600.0);
        assert_eq!(MEAT_SPRAY_ANGULAR, [3000.0, 1000.0, 2000.0]);
        assert_eq!(SPRITE_EXPLOSION_MODEL, "progs/s_explod.spr");
        assert_eq!(SPRITE_EXPLOSION_DELAY, 0.1);
    }

    #[test]
    fn backpack_messages() {
        assert_eq!(backpack_classic(Some("shotgun"), true, 5, 0, 0, 0, &[]), "You get the Shotgun, 5 shells");
        assert_eq!(backpack_classic(Some("shotgun"), false, 5, 0, 0, 0, &[]), "You get 5 shells");
        assert_eq!(backpack_classic(None, false, 0, 0, 0, 0, &[]), "You get ");
        assert_eq!(
            backpack_classic(None, false, 1, 2, 3, 4, &[("rogue:ammo/plasma", 7), ("q1:ammo/cells", 9)]),
            "You get 1 shells, 2 nails, 3 rockets, 4 cells, 7 plasma balls"
        );
        assert_eq!(backpack_extra_name("rogue:ammo/lava-nails"), Some(("lava nails", "$qc_backpack_lava_nails")));
        assert_eq!(backpack_extra_name("q1:ammo/cells"), None);
        assert_eq!(
            backpack_rerelease_parts(Some("lightning"), true, 0, 0, 0, 15, &[]),
            vec![("$qc_backpack_got".to_string(), None), ("$qc_thunderbolt".to_string(), None), (", ".to_string(), None), ("$qc_backpack_cells".to_string(), Some(15))]
        );
        assert_eq!(backpack_rerelease_parts(None, false, 0, 0, 0, 0, &[]), vec![("$qc_backpack_got".to_string(), None)]);
    }

    #[test]
    fn backpack_floors() {
        assert_eq!(backpack_floor(Some("shotgun"), true), [5, 0, 0, 0]);
        assert_eq!(backpack_floor(Some("supernailgun"), true), [0, 20, 0, 0]);
        assert_eq!(backpack_floor(Some("grenadelauncher"), true), [0, 0, 5, 0]);
        assert_eq!(backpack_floor(Some("lightning"), true), [0, 0, 0, 15]);
        assert_eq!(backpack_floor(Some("lightning"), false), [0, 0, 0, 0]);
        assert_eq!(backpack_floor(None, true), [0, 0, 0, 0]);
        assert_eq!(backpack_dropped(2, 50, 1, 0, Some("shotgun"), true), [5, 50, 1, 0]);
        assert_eq!(backpack_dropped(9, 1, 1, 1, Some("shotgun"), true), [9, 1, 1, 1]);
        assert_eq!(backpack_launch_velocity(0.5, 1.0), [0.0, 100.0, 300.0]);
        assert_eq!(backpack_origin([1.0, 2.0, 3.0]), [1.0, 2.0, -21.0]);
    }

    #[test]
    fn backpack_pickup_rules() {
        assert!(backpack_always(true, 0, false));
        assert!(!backpack_always(true, 1, false));
        assert!(!backpack_always(true, 0, true));
        assert!(backpack_underwater(false, true, true, 1, true));
        assert!(!backpack_underwater(false, true, true, 0, true));
        assert!(!backpack_underwater(false, true, true, 1, false));
        assert!(!backpack_underwater(true, true, true, 1, true));
        assert_eq!(backpack_pickup_selection(false, false, true), "never");
        assert_eq!(backpack_pickup_selection(true, true, true), "never");
        assert_eq!(backpack_pickup_selection(true, false, true), "always");
        assert_eq!(backpack_pickup_selection(true, false, false), "better");
        assert!(backpack_owner_blocked(120.5, 0.0, 0.0));
        assert!(!backpack_owner_blocked(120.0, 0.0, 0.0));
        // TS projectiles.ts:171 `pack.nextThink - game.time > 120 - (ownerPickupDelay ?? 0)`:
        // with delay 10 the threshold is 110, so 115 is inside the owner window (blocked)
        // and 110 is exactly on the boundary (not blocked).
        assert!(backpack_owner_blocked(115.0, 0.0, 10.0));
        assert!(!backpack_owner_blocked(110.0, 0.0, 10.0));
    }

    #[test]
    fn laser_and_grenades() {
        assert_eq!(laser_hit_point([10.0, 0.0, 0.0], [600.0, 0.0, 0.0]), [2.0, 0.0, 0.0]);
        assert_eq!(laser_hit_point([10.0, 0.0, 0.0], [0.0, 0.0, 0.0]), [10.0, 0.0, 0.0]);
        assert_eq!(ogre_grenade_velocity([1.0, 0.0, 0.0], false, 0, 0.0, 0.0, 0.5, [0.0, 1.0, 0.0], 0.5), [600.0, 0.0, 200.0]);
        // Nightmare: high boost moves z toward 300.
        assert_eq!(ogre_grenade_velocity([1.0, 0.0, 0.0], true, 1, 100.0, 0.0, 0.0, [0.0, 1.0, 0.0], 0.5), [600.0, 0.0, 250.0]);
        // Nightmare: low boost moves z toward 100.
        assert_eq!(ogre_grenade_velocity([1.0, 0.0, 0.0], true, 1, -100.0, 400.0, 1.0, [0.0, 1.0, 0.0], 0.5), [600.0, 0.0, 125.0]);
        // Corner flags need bloody AND projectiles == 1.
        assert_eq!(ogre_grenade_velocity([1.0, 0.0, 0.0], true, 0, 100.0, 0.0, 0.0, [0.0, 1.0, 0.0], 0.5), [600.0, 0.0, 200.0]);
        assert_eq!(zombie_grenade_origin([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [-10.0, -22.0, 30.0]), [-10.0, -22.0, 6.0]);
        assert_eq!(zombie_grenade_velocity([0.0, 1.0, 0.0]), [0.0, 600.0, 200.0]);
        assert_eq!(VORE_BALL_ZOMBIE_DAMAGE, 110);
        assert_eq!(VORE_BALL_RADIUS, 40);
        assert_eq!(vor_ball_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 13.0]);
        let vor = vor_ball_direction([30.0, 40.0, -10.0], [0.0, 0.0, 0.0]);
        assert!((vor[0] - 0.6).abs() < 1e-9 && (vor[1] - 0.8).abs() < 1e-9 && vor[2].abs() < 1e-9);
        assert_eq!(vor_ball_delay(1000.0), 2.0);
        assert_eq!(vor_ball_delay(1.0), 0.1);
    }

    #[test]
    fn lightning_vectors() {
        assert_eq!(lightning_origin([0.0, 0.0, 0.0]), [0.0, 0.0, 40.0]);
        assert_eq!(lightning_target([0.0, 0.0, 0.0]), [0.0, 0.0, 16.0]);
        assert_eq!(lightning_side([0.0, 2.0, 0.0]), [-32.0, -32.0, 0.0]);
        assert_eq!((LIGHTNING_RANGE, LIGHTNING_DAMAGE, LIGHTNING_BLOOD), (600.0, 10, 40));
    }

    #[test]
    fn backpack_autoswitch_table() {
        assert!(backpack_autoswitch(true, false, false, true));
        assert!(backpack_autoswitch(false, true, false, true));
        assert!(backpack_autoswitch(false, false, true, false));
        assert!(!backpack_autoswitch(false, false, true, true));
        assert!(!backpack_autoswitch(false, false, false, false));
        assert_eq!((BACKPACK_LIFETIME, VORE_HOME_DELAY), (120.0, 0.2));
        assert_eq!(LASER_BLOOD, 15);
    }
}
