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

const MAX_SAFE_INTEGER: i64 = 9007199254740991;

/// Emulates `Number.parseInt(s, 10)`: prefix digits, trailing junk ignored,
/// safe-integer range (`Number.isSafeInteger`).
fn js_parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let (sign, rest) = if s.starts_with('+') || s.starts_with('-') {
        (if s.starts_with('-') { -1i64 } else { 1i64 }, &s[1..])
    } else {
        (1i64, s)
    };
    if rest.is_empty() || !rest.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let mut digits = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    let stripped = digits.trim_start_matches('0');
    let effective = if stripped.is_empty() { "0" } else { stripped };
    if effective.len() > 16 {
        return None;
    }
    let val: i64 = effective.parse().ok()?;
    let signed = sign * val;
    if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&signed) {
        return None;
    }
    Some(signed)
}

/// Start item entry.
#[derive(Clone, Debug, PartialEq)]
pub struct StartItem {
    pub classname: String,
    pub count: i64,
}

/// Parse start items: `;`-separated, classname + optional count.
/// Count uses JS `parseInt` semantics (trailing junk ignored).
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
                let count_str = value[space + 1..].trim();
                let count = js_parse_int(count_str)?;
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
