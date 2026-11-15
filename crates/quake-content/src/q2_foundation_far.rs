// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation far kernels: angular motion scheduling, infinite-ammo
//! exemption, rerelease ammo limits, start-item parsing.

/// Angular begin: time = length / speed.
pub fn angular_time(length: f64, speed: f64) -> f64 {
    length / speed
}
/// Angular schedule: floor(time/frame)*frame.
pub fn angular_schedule(time: f64, frame: f64) -> f64 {
    (time / frame).floor() * frame
}
/// Angular accel step: speed grows by accel up to entity speed.
pub fn angular_accel(state: f64, accel: f64, entity_speed: f64) -> f64 {
    (state + accel).min(entity_speed)
}
/// Angular final velocity: delta / frame.
pub fn angular_final(delta: f64, frame: f64) -> f64 {
    delta / frame
}
/// Infinite-ammo exemption: rerelease trap/tesla.
pub fn no_infinite_ammo(rerelease: bool, ammo: &str) -> bool {
    rerelease && (ammo == "q2:ammo_trap" || ammo == "q2:ammo_tesla")
}

/// Rerelease ammo limits: (ammo, tag, capacity, bandolier, pack).
pub const RERELEASE_AMMO: [(&str, usize, usize, Option<usize>, Option<usize>); 12] = [
    ("ammo_bullets", 0, 200, Some(250), Some(300)),
    ("ammo_shells", 1, 100, Some(150), Some(200)),
    ("ammo_rockets", 2, 50, None, Some(100)),
    ("ammo_grenades", 3, 50, None, Some(100)),
    ("ammo_cells", 4, 200, Some(250), Some(300)),
    ("ammo_slugs", 5, 50, Some(75), Some(100)),
    ("ammo_magslug", 6, 50, Some(75), Some(100)),
    ("ammo_trap", 7, 5, None, None),
    ("ammo_flechettes", 8, 200, Some(250), Some(300)),
    ("ammo_tesla", 9, 5, None, None),
    ("ammo_disruptor", 10, 12, Some(21), Some(30)),
    ("ammo_prox", 11, 50, None, None),
];

/// Start item entry.
#[derive(Clone, Debug, PartialEq)]
pub struct StartItem {
    pub classname: String,
    pub count: i64,
}

/// Parse start items: `;`-separated, classname + optional count.
pub fn parse_start_items(expression: &str) -> Option<Vec<StartItem>> {
    let mut out = Vec::new();
    for value in expression.split(';') {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let (classname, count) = match value.find(char::is_whitespace) {
            None => (value.to_string(), 1i64),
            Some(space) => {
                let count: i64 = value[space + 1..].trim().parse().ok()?;
                (value[..space].to_string(), count)
            }
        };
        if classname.is_empty()
            || !classname
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        out.push(StartItem { classname, count });
    }
    Some(out)
}

#[cfg(test)]
mod q2_foundation_far_tests {
    use super::*;

    #[test]
    fn angular() {
        assert_eq!(angular_time(100.0, 20.0), 5.0);
        assert_eq!(angular_schedule(5.3, 0.1), 5.2);
        assert_eq!(angular_accel(10.0, 5.0, 100.0), 15.0f64.min(100.0));
        assert_eq!(angular_final(10.0, 0.1), 100.0);
    }

    #[test]
    fn ammo() {
        assert!(no_infinite_ammo(true, "q2:ammo_trap"));
        assert!(no_infinite_ammo(true, "q2:ammo_tesla"));
        assert!(!no_infinite_ammo(true, "q2:ammo_cells"));
        assert!(!no_infinite_ammo(false, "q2:ammo_trap"));
        assert_eq!(RERELEASE_AMMO.len(), 12);
        assert_eq!(
            RERELEASE_AMMO[0],
            ("ammo_bullets", 0, 200, Some(250), Some(300))
        );
        assert_eq!(
            RERELEASE_AMMO[10],
            ("ammo_disruptor", 10, 12, Some(21), Some(30))
        );
        assert_eq!(RERELEASE_AMMO[7], ("ammo_trap", 7, 5, None, None));
    }

    #[test]
    fn start_items() {
        let items = parse_start_items("weapon_shotgun; ammo_shells 40 ;weapon_railgun").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].count, 40);
        assert_eq!(items[0].count, 1);
        assert_eq!(items[2].classname, "weapon_railgun");
        assert_eq!(parse_start_items(""), Some(vec![]));
        assert!(parse_start_items("bad-name").is_none());
        assert!(parse_start_items("weapon_x notanumber").is_none());
    }
}
