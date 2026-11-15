// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon kernels: qc-math, light ramps, rope segments, corpse poses,
//! coop-spawn floors. Pure core of `src/content/q1/addons/*.ts`.

/// `gremlinWeapon` in `src/content/q1/missionpacks/monsters/gremlin-weapons.ts`:
/// the Gremlin's stolen weapon must be a known weapon.
pub fn gremlin_weapon(field: Option<&str>) -> Option<&'static str> {
    let field = field?;
    const WEAPONS: [&str; 11] = [
        "axe",
        "shotgun",
        "supershotgun",
        "nailgun",
        "supernailgun",
        "grenadelauncher",
        "rocketlauncher",
        "lightning",
        "hipnotic:laser",
        "hipnotic:proximity",
        "hipnotic:mjolnir",
    ];
    WEAPONS.iter().copied().find(|weapon| *weapon == field)
}

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// qcCos: degrees through cosine, binary32.
pub fn qc_cos(degrees: f64) -> f64 {
    f((f(degrees) * std::f64::consts::PI / 180.0).cos())
}

/// Screenshake defaults: wait 2, damage 3.
pub const SHAKE_WAIT: f64 = 2.0;
/// Screenshake damage.
pub const SHAKE_DAMAGE: f64 = 3.0;
/// Lightning particle color (mg3 vs other).
pub fn lightning_color(mg3: bool) -> u32 {
    if mg3 { 246 } else { 225 }
}

/// Lightning impact particle count.
pub fn lightning_count(damage: i64) -> i64 {
    damage * 4
}

/// Why-chain delay add.
pub const WHY_CHAIN_DELAY: f64 = 0.2;

/// Fog default density.
pub const FOG_DEFAULT_DENSITY: f64 = 0.05;
/// Fog trigger delay default.
pub const FOG_TRIGGER_DELAY: f64 = 0.5;
/// Fog color normalized from 0-255.
pub fn fog_color_normalize(color: [f64; 3]) -> Option<[f64; 3]> {
    if color[0] > 1.0 || color[1] > 1.0 || color[2] > 1.0 {
        Some([color[0] / 255.0, color[1] / 255.0, color[2] / 255.0])
    } else {
        None
    }
}

/// Fog transition tween clamped 0..1.
pub fn fog_tween(position: f64, size: f64) -> f64 {
    (position / size).clamp(0.0, 1.0)
}

/// Hurt trigger defaults.
pub const HURT_DAMAGE: f64 = 5.0;
pub const HURT_WAIT: f64 = 1.0;
/// Push trigger default speed.
pub const PUSH_SPEED: f64 = 1000.0;
/// Multiple trigger default wait.
pub const MULTIPLE_WAIT: f64 = 0.2;
/// Secret trigger sounds default.
pub const SECRET_SOUNDS: i32 = 1;
/// Bob default destination z.
pub const BOB_DEST_Z: f64 = 64.0;
/// Bob default wait.
pub const BOB_WAIT: f64 = 10.0;
/// Bob blocked cooldown.
pub const BOB_BLOCKED_COOLDOWN: f64 = 0.5;
/// Toss default movedir z.
pub const TOSS_MOVEDIR_Z: f64 = 200.0;
/// Toss origin speed default.
pub const TOSS_SPEED: f64 = 200.0;
/// Toss cascade cap.
pub const TOSS_CASCADE_CAP: f64 = 16384.0;

/// Light style letter for a ramp fraction.
pub fn addon_light_style(fraction: f64, full_range: bool) -> char {
    let maximum = if full_range { 25 } else { 12 };
    let index = if fraction <= 0.0 {
        0
    } else if fraction >= 1.0 {
        maximum
    } else {
        (fraction * (maximum as f64 + 1.0)).floor() as usize
    };
    (b'a' + index as u8) as char
}

/// `mg3UpgradeFlag`: upgrade flag for a map (`map2b` special, `secret6`
/// special, the 13 `mapN`/`secretN` slots are bits 0..12).
pub fn mg3_upgrade_flag(map: &str) -> i64 {
    if map == "map2b" {
        return 8192;
    }
    const MAPS: [&str; 13] = [
        "map1", "map2", "map3", "map4", "map5", "map6", "map7", "map8", "secret1", "secret2",
        "secret3", "secret4", "secret5",
    ];
    if let Some(index) = MAPS.iter().position(|name| *name == map) {
        return 1 << index;
    }
    if map == "secret6" {
        return 16384;
    }
    0
}

/// `mg3UpgradedMaximum`: each set flag bit (0..22) adds 10 to the base.
pub fn mg3_upgraded_maximum(base: i64, flags: i64) -> i64 {
    let mut result = base;
    for bit in 0..23 {
        if (flags & (1 << bit)) != 0 {
            result += 10;
        }
    }
    result
}

/// MG3 upgrade definitions: (type, parm, base, deathmatch, model, label, ammo).
pub const MG3_UPGRADES: [(&str, &str, i64, i64, &str, &str, Option<&str>); 5] = [
    ("health", "parm10", 50, 100, "item_h_player", "health", None),
    ("shells", "parm11", 50, 100, "backpackshells", "shell", Some("q1:ammo/shells")),
    ("nails", "parm12", 100, 200, "backpacknails", "nail", Some("q1:ammo/nails")),
    ("rockets", "parm13", 20, 100, "backpacker", "rocket", Some("q1:ammo/rockets")),
    ("cells", "parm14", 100, 200, "backpackcells", "cell", Some("q1:ammo/cells")),
];

/// MG3 travel parameter names.
pub const MG3_TRAVEL_PARMS: [&str; 6] = ["parm10", "parm11", "parm12", "parm13", "parm14", "parm15"];

/// MG3 hammer strike damage: zombie 120, low-health 80, else 40.
pub fn mg3_hammer_damage(classname: &str, health: i32) -> i32 {
    if classname == "monster_zombie" || classname == "monster_szombie" {
        120
    } else if health - 40 < 0 {
        80
    } else {
        40
    }
}
/// `mg3HammerBodyFrame`: hammer body view frame, or None outside the window.
pub fn mg3_hammer_body_frame(weapon: &str, animation_at: f64, weapon_frame: i32, body_base: i64) -> Option<i64> {
    if weapon != "mg3:mjolnir" || animation_at < 0.0 || !(1..=4).contains(&weapon_frame) {
        return None;
    }
    Some(body_base + weapon_frame as i64)
}

/// `mg3Capacity`: deathmatch override, else upgraded maximum from parm flags.
pub fn mg3_capacity(base: i64, deathmatch: i64, deathmatch_mode: bool, parm_flags: i64) -> i64 {
    if deathmatch_mode {
        deathmatch
    } else {
        mg3_upgraded_maximum(base, parm_flags)
    }
}

/// Ramp use toggle: 3/0 -> 1, else 3.
pub fn ramp_use(state: i32) -> i32 {
    if state == 3 || state == 0 {
        1
    } else {
        3
    }
}

/// Rope model count from pole length.
pub fn rope_models(length: f64) -> usize {
    let segments = (length / 32.0).floor() as usize;
    segments.div_ceil(4).clamp(0, 32)
}

/// Corpse pose table: (model base, frame) by style.
pub const CORPSE_POSES: [(&str, usize); 38] = [
    ("demon", 53),
    ("dog", 16),
    ("dog", 25),
    ("enforcer", 54),
    ("enforcer", 65),
    ("fish", 38),
    ("hknight", 53),
    ("hknight", 62),
    ("knight", 85),
    ("knight", 96),
    ("ogre", 116),
    ("ogre", 126),
    ("shalrath", 22),
    ("shambler", 87),
    ("soldier", 17),
    ("soldier", 28),
    ("wizard", 53),
    ("player", 49),
    ("player", 60),
    ("player", 69),
    ("player", 84),
    ("player", 93),
    ("player", 102),
    ("h_demon", 0),
    ("h_dog", 0),
    ("h_guard", 0),
    ("h_hellkn", 0),
    ("h_knight", 0),
    ("h_mega", 0),
    ("h_ogre", 0),
    ("h_player", 0),
    ("h_shal", 0),
    ("h_shams", 0),
    ("h_wizard", 0),
    ("h_zombie", 0),
    ("gib1", 0),
    ("gib2", 0),
    ("gib3", 0),
];

/// Corpse model path.
pub fn corpse_model(style: usize) -> Option<String> {
    CORPSE_POSES
        .get(style)
        .map(|pose| format!("progs/{}.mdl", pose.0))
}

/// Ambient sound table: (classname, sound base, volume).
pub const AMBIENTS: [(&str, &str, f64); 9] = [
    ("ambient_suck_wind", "suck1", 1.0),
    ("ambient_drone", "drone6", 0.5),
    ("ambient_flouro_buzz", "buzz1", 1.0),
    ("ambient_drip", "drip1", 0.5),
    ("ambient_comp_hum", "comp1", 1.0),
    ("ambient_thunder", "thunder1", 0.5),
    ("ambient_light_buzz", "fl_hum1", 0.5),
    ("ambient_swamp1", "swamp1", 0.5),
    ("ambient_swamp2", "swamp2", 0.5),
];

/// Coop-spawn ammo floors: (weapon group, ammo item, count).
pub const COOP_FLOORS: [([&str; 2], &str, usize); 3] = [
    (["nailgun", "supernailgun"], "q1:ammo/nails", 30),
    (["grenadelauncher", "rocketlauncher"], "q1:ammo/rockets", 4),
    (["lightning", ""], "q1:ammo/cells", 12),
];

/// Ammo missing below a floor.
pub fn ammo_missing(floor_count: usize, held: usize) -> usize {
    floor_count.saturating_sub(held)
}

#[cfg(test)]
mod q1_addon_kernels_tests {
    use super::*;

    #[test]
    fn math_helpers() {
        assert_eq!(qc_cos(0.0), 1.0);
        assert_eq!(qc_cos(180.0), -1.0);
        assert_eq!(addon_light_style(0.0, false), 'a');
        assert_eq!(addon_light_style(1.0, false), 'm');
        assert_eq!(addon_light_style(1.0, true), 'z');
        assert_eq!(addon_light_style(0.5, true), 'n');
        assert_eq!(ramp_use(0), 1);
        assert_eq!(ramp_use(3), 1);
        assert_eq!(ramp_use(1), 3);
        assert_eq!(rope_models(0.0), 0);
        assert_eq!(rope_models(128.0), 1);
        assert_eq!(rope_models(99999.0), 32);
        assert_eq!(SHAKE_WAIT, 2.0);
        assert_eq!(lightning_color(true), 246);
        assert_eq!(lightning_color(false), 225);
        assert_eq!(lightning_count(5), 20);
        assert_eq!(FOG_DEFAULT_DENSITY, 0.05);
        assert_eq!(fog_tween(0.5, 1.0), 0.5);
        assert_eq!(fog_tween(2.0, 1.0), 1.0);
        assert_eq!(HURT_DAMAGE, 5.0);
        assert_eq!(PUSH_SPEED, 1000.0);
        assert_eq!(MULTIPLE_WAIT, 0.2);
        assert_eq!(BOB_DEST_Z, 64.0);
        assert_eq!(TOSS_SPEED, 200.0);
    }

    #[test]
    fn corpses_and_coop() {
        assert_eq!(CORPSE_POSES.len(), 38);
        assert_eq!(corpses_first_last(), ("demon", 0));
        assert_eq!(corpse_model(0).as_deref(), Some("progs/demon.mdl"));
        assert_eq!(corpse_model(37).as_deref(), Some("progs/gib3.mdl"));
        assert_eq!(corpse_model(38), None);
        assert_eq!(AMBIENTS.len(), 9);
        assert_eq!(COOP_FLOORS.len(), 3);
        assert_eq!(ammo_missing(30, 10), 20);
        assert_eq!(ammo_missing(30, 40), 0);
    }

    fn corpses_first_last() -> (&'static str, usize) {
        (CORPSE_POSES[0].0, CORPSE_POSES[37].1)
    }

    #[test]
    fn gremlin_weapon_lookup() {
        assert_eq!(gremlin_weapon(Some("axe")), Some("axe"));
        assert_eq!(gremlin_weapon(Some("hipnotic:mjolnir")), Some("hipnotic:mjolnir"));
        assert_eq!(gremlin_weapon(Some("railgun")), None);
        assert_eq!(gremlin_weapon(None), None);
    }

    #[test]
    fn mg3_upgrade_math() {
        assert_eq!(mg3_upgrade_flag("map1"), 1);
        assert_eq!(mg3_upgrade_flag("map8"), 1 << 7);
        assert_eq!(mg3_upgrade_flag("map2b"), 8192);
        assert_eq!(mg3_upgrade_flag("secret6"), 16384);
        assert_eq!(mg3_upgrade_flag("secret5"), 1 << 12);
        assert_eq!(mg3_upgrade_flag("other"), 0);
        assert_eq!(mg3_upgraded_maximum(50, 0), 50);
        assert_eq!(mg3_upgraded_maximum(50, 1), 60);
        assert_eq!(mg3_upgraded_maximum(50, 1 | (1 << 22)), 70);
        assert_eq!(MG3_UPGRADES.len(), 5);
        assert_eq!(MG3_UPGRADES[0].0, "health");
        assert_eq!(MG3_TRAVEL_PARMS.len(), 6);
        assert_eq!(mg3_capacity(50, 100, true, 0), 100);
        assert_eq!(mg3_capacity(50, 100, false, 1), 60);
        assert_eq!(mg3_hammer_body_frame("mg3:mjolnir", 0.0, 2, 100), Some(102));
        assert_eq!(mg3_hammer_body_frame("axe", 0.0, 2, 100), None);
        assert_eq!(mg3_hammer_damage("monster_zombie", 100), 120);
        assert_eq!(mg3_hammer_damage("monster_army", 100), 40);
        assert_eq!(mg3_hammer_body_frame("mg3:mjolnir", -1.0, 2, 100), None);
        assert_eq!(mg3_hammer_body_frame("mg3:mjolnir", 0.0, 5, 100), None);
    }
}
