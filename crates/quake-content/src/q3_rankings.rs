// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 rankings kernels. Pure core of
//! `src/content/q3/base/game/rankings.ts`: report-key tables from
//! g_rankings.c/h and the report emission sequences.

pub const WP_NONE: i32 = 0;
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
/// MOD_GRAPPLE: 23 in base Q3, 28 under missionpack (MOD_NAIL takes 23).
pub const GRAPPLE_DEATH_BASE: i32 = 23;
pub const GRAPPLE_DEATH_MISSIONPACK: i32 = 28;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub self_id: i32,
    pub other: i32,
    pub key: i32,
    pub value: i32,
    pub accumulate: bool,
}

/// Fire report keys per weapon (None for gauntlet and unknown weapons).
pub fn fire_key(weapon: i32) -> Option<i32> {
    match weapon {
        WP_MACHINEGUN => Some(1111020202),
        WP_SHOTGUN => Some(1111020302),
        WP_GRENADE_LAUNCHER => Some(1111020402),
        WP_ROCKET_LAUNCHER => Some(1111020502),
        WP_LIGHTNING => Some(1111020802),
        WP_RAILGUN => Some(1111020702),
        WP_PLASMAGUN => Some(1111020602),
        WP_BFG => Some(1111020902),
        WP_GRAPPLING_HOOK => Some(1111021002),
        _ => None,
    }
}

/// Pickup-weapon report keys per weapon.
pub fn pickup_weapon_key(weapon: i32) -> Option<i32> {
    match weapon {
        WP_GAUNTLET => Some(1111020109),
        WP_MACHINEGUN => Some(1111020209),
        WP_SHOTGUN => Some(1111020309),
        WP_GRENADE_LAUNCHER => Some(1111020409),
        WP_ROCKET_LAUNCHER => Some(1111020509),
        WP_LIGHTNING => Some(1111020809),
        WP_RAILGUN => Some(1111020709),
        WP_PLASMAGUN => Some(1111020609),
        WP_BFG => Some(1111020909),
        WP_GRAPPLING_HOOK => Some(1111021009),
        _ => None,
    }
}

/// Pickup-ammo report keys per weapon.
pub fn pickup_ammo_key(weapon: i32) -> Option<i32> {
    match weapon {
        WP_MACHINEGUN => Some(1111030100),
        WP_SHOTGUN => Some(1111030200),
        WP_GRENADE_LAUNCHER => Some(1111030300),
        WP_ROCKET_LAUNCHER => Some(1111030400),
        WP_LIGHTNING => Some(1111030700),
        WP_RAILGUN => Some(1111030600),
        WP_PLASMAGUN => Some(1111030500),
        WP_BFG => Some(1111030800),
        _ => None,
    }
}

/// Suicide/death count keys per means of death (111102xx01).
pub fn suicide_key(means_of_death: i32, grapple_death: i32) -> i32 {
    match means_of_death {
        2 => 1111020101,
        3 => 1111020201,
        1 => 1111020301,
        4 | 5 => 1111020401,
        6 | 7 => 1111020501,
        8 | 9 => 1111020601,
        10 => 1111020701,
        11 => 1111020801,
        12 | 13 => 1111020901,
        m if m == grapple_death => 1111021001,
        _ => 1111021101,
    }
}

/// Kill count keys per means of death (121102xx00).
pub fn kill_key(means_of_death: i32, grapple_death: i32) -> i32 {
    match means_of_death {
        2 => 1211020100,
        3 => 1211020200,
        1 => 1211020300,
        4 | 5 => 1211020400,
        6 | 7 => 1211020500,
        8 | 9 => 1211020600,
        10 => 1211020700,
        11 => 1211020800,
        12 | 13 => 1211020900,
        m if m == grapple_death => 1211021000,
        _ => 1211021100,
    }
}

/// Environmental-death keys per means of death (111108xx00).
pub fn env_death_key(means_of_death: i32) -> i32 {
    match means_of_death {
        14 => 1111080100,
        15 => 1111080200,
        16 => 1111080300,
        17 => 1111080400,
        18 => 1111080500,
        19 => 1111080600,
        20 => 1111080700,
        22 => 1111080800,
        _ => 1111080900,
    }
}

/// Damage report key triple (hit, damage, splash) per means of death.
pub fn damage_keys(
    means_of_death: i32,
    grapple_death: i32,
    attacker_side: bool,
) -> (i32, i32, i32) {
    let (hit, damage, splash) = match means_of_death {
        2 => (1111020104, 1111020106, 0),
        3 => (1111020204, 1111020206, 0),
        1 => (1111020304, 1111020306, 0),
        4 | 5 => (1111020404, 1111020406, 1111020408),
        6 | 7 => (1111020504, 1111020506, 1111020508),
        8 | 9 => (1111020604, 1111020606, 1111020608),
        10 => (1111020704, 1111020706, 0),
        11 => (1111020804, 1111020806, 0),
        12 | 13 => (1111020904, 1111020906, 1111020908),
        m if m == grapple_death => (1111021004, 1111021006, 0),
        _ => (1111021104, 1111021106, 0),
    };
    if attacker_side {
        let adjust = |k: i32| {
            if k == 0 {
                0
            } else {
                // attacker keys shift the last two digits down by one
                let base = (k / 100) * 100;
                let tail = k % 100;
                base + (tail - 1)
            }
        };
        (adjust(hit), adjust(damage), adjust(splash))
    } else {
        (hit, damage, splash)
    }
}

/// Means of death that produce splash damage reports.
pub fn is_splash(means_of_death: i32) -> bool {
    matches!(means_of_death, 5 | 7 | 9 | 13)
}

/// Means of death that skip damage reports entirely.
pub fn skips_damage(means_of_death: i32) -> bool {
    matches!(means_of_death, 14 | 15 | 16 | 17 | 18 | 19 | 20 | 22)
}

/// Gauntlet fire reports are suppressed; everything else emits the base key.
pub fn fire_reports(self_id: i32, weapon: i32) -> Vec<Report> {
    if weapon == WP_GAUNTLET {
        return vec![];
    }
    let mut reports = vec![Report {
        self_id,
        other: -1,
        key: 1111020002,
        value: 1,
        accumulate: true,
    }];
    if let Some(key) = fire_key(weapon) {
        reports.push(Report {
            self_id,
            other: -1,
            key,
            value: 1,
            accumulate: true,
        });
    }
    reports
}

/// Weapon-time report keys per weapon.
pub fn weapon_time_key(weapon: i32) -> Option<i32> {
    match weapon {
        WP_GAUNTLET => Some(1111020110),
        WP_MACHINEGUN => Some(1111020210),
        WP_SHOTGUN => Some(1111020310),
        WP_GRENADE_LAUNCHER => Some(1111020410),
        WP_ROCKET_LAUNCHER => Some(1111020510),
        WP_LIGHTNING => Some(1111020810),
        WP_RAILGUN => Some(1111020710),
        WP_PLASMAGUN => Some(1111020610),
        WP_BFG => Some(1111020910),
        WP_GRAPPLING_HOOK => Some(1111021010),
        _ => None,
    }
}

#[cfg(test)]
mod q3_rankings_tests {
    use super::*;

    #[test]
    fn key_tables() {
        assert_eq!(fire_key(WP_MACHINEGUN), Some(1111020202));
        assert_eq!(fire_key(WP_SHOTGUN), Some(1111020302));
        assert_eq!(fire_key(WP_RAILGUN), Some(1111020702));
        assert_eq!(fire_key(WP_LIGHTNING), Some(1111020802));
        assert_eq!(fire_key(WP_GAUNTLET), None);
        assert_eq!(fire_key(WP_NONE), None);
        assert_eq!(pickup_weapon_key(WP_GAUNTLET), Some(1111020109));
        assert_eq!(pickup_weapon_key(WP_BFG), Some(1111020909));
        assert_eq!(pickup_ammo_key(WP_PLASMAGUN), Some(1111030500));
        assert_eq!(pickup_ammo_key(WP_GRENADE_LAUNCHER), Some(1111030300));
        assert_eq!(weapon_time_key(WP_SHOTGUN), Some(1111020310));
        assert_eq!(weapon_time_key(WP_GRAPPLING_HOOK), Some(1111021010));
        assert_eq!(GRAPPLE_DEATH_BASE, 23);
        assert_eq!(GRAPPLE_DEATH_MISSIONPACK, 28);
    }

    #[test]
    fn death_and_damage_keys() {
        assert_eq!(suicide_key(4, 23), 1111020401);
        assert_eq!(suicide_key(9, 23), 1111020601);
        assert_eq!(suicide_key(23, 23), 1111021001);
        assert_eq!(suicide_key(99, 23), 1111021101);
        assert_eq!(kill_key(2, 23), 1211020100);
        assert_eq!(kill_key(28, 28), 1211021000);
        assert_eq!(env_death_key(14), 1111080100);
        assert_eq!(env_death_key(22), 1111080800);
        assert_eq!(env_death_key(21), 1111080900);
        assert_eq!(
            damage_keys(4, 23, false),
            (1111020404, 1111020406, 1111020408)
        );
        assert_eq!(
            damage_keys(4, 23, true),
            (1111020403, 1111020405, 1111020407)
        );
        assert_eq!(damage_keys(2, 23, false), (1111020104, 1111020106, 0));
        assert_eq!(damage_keys(2, 23, true), (1111020103, 1111020105, 0));
        assert!(is_splash(5) && is_splash(13) && !is_splash(4));
        assert!(skips_damage(22) && !skips_damage(21));
    }

    #[test]
    fn fire_report_sequences() {
        assert!(fire_reports(3, WP_GAUNTLET).is_empty());
        let reports = fire_reports(3, WP_ROCKET_LAUNCHER);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].key, 1111020002);
        assert_eq!(reports[1].key, 1111020502);
        // Unknown weapon still emits the base key only.
        assert_eq!(fire_reports(3, WP_NAILGUN).len(), 1);
        assert_eq!(WP_NAILGUN, 11);
    }
}
