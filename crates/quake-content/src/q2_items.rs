// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 item helpers. Port of `src/content/q2/foundation/start-items.ts`,
//! `infinite-ammo.ts`, `rerelease-ammo.ts`, `shadow-lights.ts`.

/// One parsed Q2 start item (classname + count).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2StartItem {
    pub classname: String,
    pub count: i64,
}

const MAX_SAFE_INTEGER: i64 = 9007199254740991;

/// Emulates `Number.parseInt(s, 10)`: parses an optional sign then a prefix of
/// ASCII digits, stopping at the first non-digit (trailing junk ignored).
/// Returns None when there is no digit prefix or the value is not a safe
/// integer (TS `Number.isSafeInteger`).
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
    if signed > MAX_SAFE_INTEGER || signed < -MAX_SAFE_INTEGER {
        return None;
    }
    Some(signed)
}

/// Port of `parseQ2StartItems`: semicolon-separated pickups, one count per
/// entry (default 1). Classnames must be `[a-zA-Z0-9_]+` and counts safe
/// integers; either failure is an error. Count uses JS `parseInt` semantics
/// (trailing junk ignored, e.g. "12abc" -> 12).
pub fn parse_q2_start_items(expression: &str) -> Result<Vec<Q2StartItem>, String> {
    let mut out = Vec::new();
    for value in expression.split(';') {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let (classname, count) = match value.find(|c: char| c.is_whitespace()) {
            None => (value, 1i64),
            Some(space) => {
                let count_str = value[space + 1..].trim();
                let count = js_parse_int(count_str)
                    .ok_or_else(|| format!("Invalid Q2 starting item: {}", value))?;
                (&value[..space], count)
            }
        };
        if classname.is_empty()
            || !classname
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(format!("Invalid Q2 starting item: {}", value));
        }
        out.push(Q2StartItem {
            classname: classname.to_string(),
            count,
        });
    }
    Ok(out)
}

/// IF_NO_INFINITE_AMMO: trap and tesla ammo is spent even under g_infinite_ammo.
pub fn no_infinite_ammo(rerelease: bool, ammo: &str) -> bool {
    rerelease && (ammo == "q2:ammo_trap" || ammo == "q2:ammo_tesla")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AmmoLimits {
    pub tag: usize,
    pub capacity: i32,
    pub bandolier: Option<i32>,
    pub pack: Option<i32>,
}

/// Ammunition capacities of the rerelease game DLL (client.pers.max_ammo[12]).
pub fn rerelease_ammo_limits(classname: &str) -> Option<Q2AmmoLimits> {
    let (tag, capacity, bandolier, pack) = match classname {
        "ammo_bullets" => (0, 200, Some(250), Some(300)),
        "ammo_shells" => (1, 100, Some(150), Some(200)),
        "ammo_rockets" => (2, 50, None, Some(100)),
        "ammo_grenades" => (3, 50, None, Some(100)),
        "ammo_cells" => (4, 200, Some(250), Some(300)),
        "ammo_slugs" => (5, 50, Some(75), Some(100)),
        "ammo_magslug" => (6, 50, Some(75), Some(100)),
        "ammo_trap" => (7, 5, None, None),
        "ammo_flechettes" => (8, 200, Some(250), Some(300)),
        "ammo_tesla" => (9, 5, None, None),
        "ammo_disruptor" => (10, 12, Some(21), Some(30)),
        "ammo_prox" => (11, 50, None, None),
        _ => return None,
    };
    Some(Q2AmmoLimits {
        tag,
        capacity,
        bandolier,
        pack,
    })
}

/// Packed skin color for a shadow light: 0 is white, else RGB in bytes 3..1.
pub fn shadow_color(packed: i32) -> [f64; 3] {
    if packed == 0 {
        [1.0, 1.0, 1.0]
    } else {
        [
            ((packed >> 24) & 0xff) as f64 / 255.0,
            ((packed >> 16) & 0xff) as f64 / 255.0,
            ((packed >> 8) & 0xff) as f64 / 255.0,
        ]
    }
}

/// Cone cos-half-angle from degrees (default 45).
pub fn shadow_cone_cos(degrees: f64) -> f64 {
    (degrees * std::f64::consts::PI / 180.0).cos()
}

/// Lightstyle: explicit integer field, default -1 (the style target lookup
/// is the host's).
pub fn shadow_lightstyle(style: Option<i32>, field: i32) -> i32 {
    style.unwrap_or(field)
}

/// Visibility from server flag 2^0 and the spawnflag-1 flip.
pub fn shadow_visible(server_flags: i32, spawnflags: i32) -> bool {
    let flags = if spawnflags & 1 != 0 {
        server_flags ^ 1
    } else {
        server_flags
    };
    (flags & 1) == 0
}

// ---------------------------------------------------------------------------
// Live start-item grant dispatch (`parseQ2StartItems` consumers in
// `src/content/q2/foundation/start-items.ts` and the `Q2ItemModule`
// `spawn`/`spawnItem` host expectations). Planning is pure: the session
// owns the inventory writes; this layer resolves capacities and clamps
// counts, failing closed on unknown classnames and nonpositive counts.

// ---------------------------------------------------------------------------

/// Inventory capacity for a start-item classname: rerelease ammo rows
/// carry their DLL capacities, weapons are unbounded slots (32767), and
/// anything else is not grantable through this path.
pub fn start_item_capacity(classname: &str) -> Option<i32> {
    if let Some(limits) = rerelease_ammo_limits(classname) {
        return Some(limits.capacity);
    }
    if classname.starts_with("weapon_") {
        return Some(32767);
    }
    None
}

/// One planned start-item grant (`requested` from the expression,
/// `granted` after clamping to capacity, `overflow` dropped).
#[derive(Clone, Debug, PartialEq)]
pub struct StartGrant {
    pub classname: String,
    pub capacity: i32,
    pub requested: i64,
    pub granted: i64,
    pub overflow: i64,
}

/// Plan a start-item expression against current counts. Fails closed
/// (Err) on parse errors, unknown classnames, and nonpositive counts;
/// overflow is reported, never silently granted.
pub fn apply_start_items(
    expression: &str,
    current: &[(String, i64)],
) -> Result<Vec<StartGrant>, String> {
    let items = parse_q2_start_items(expression)?;
    let mut grants = Vec::with_capacity(items.len());
    for item in items {
        if item.count <= 0 {
            return Err(format!(
                "Invalid Q2 starting item count: {}",
                item.classname
            ));
        }
        let capacity = start_item_capacity(&item.classname)
            .ok_or_else(|| format!("Unknown Q2 start item: {}", item.classname))?;
        let held = current
            .iter()
            .find(|(name, _)| name == &item.classname)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        let total = held + item.count;
        let granted = total.min(capacity as i64);
        grants.push(StartGrant {
            classname: item.classname,
            capacity,
            requested: item.count,
            granted,
            overflow: total - granted,
        });
    }
    Ok(grants)
}

/// Whether a start grant is spent even under g_infinite_ammo
/// (`noInfiniteAmmo`: rerelease trap/tesla ammo). Session code uses this
/// to decide if the grant debit applies.
pub fn start_grant_spent_under_infinite(classname: &str, rerelease: bool) -> bool {
    no_infinite_ammo(rerelease, &format!("q2:{}", classname))
}

#[cfg(test)]
mod start_grant_tests {
    use super::*;

    #[test]
    fn grant_cases() {
        let grants =
            apply_start_items("weapon_blaster 1; ammo_bullets 50", &[]).unwrap();
        assert_eq!(grants.len(), 2);
        assert_eq!(grants[0].capacity, 32767);
        assert_eq!(grants[0].granted, 1);
        assert_eq!(grants[1].capacity, 200);
        assert_eq!(grants[1].granted, 50);
        assert_eq!(grants[1].overflow, 0);
        let grants =
            apply_start_items("ammo_bullets 50", &[("ammo_bullets".to_string(), 190)]).unwrap();
        assert_eq!(grants[0].granted, 200);
        assert_eq!(grants[0].overflow, 40);
        assert!(apply_start_items("item_nope 1", &[]).is_err());
        assert!(apply_start_items("ammo_bullets 0", &[]).is_err());
        assert!(apply_start_items("ammo_bullets -3", &[]).is_err());
        assert!(apply_start_items("bad-name!", &[]).is_err());
        assert_eq!(start_item_capacity("ammo_cells"), Some(200));
        assert_eq!(start_item_capacity("weapon_railgun"), Some(32767));
        assert_eq!(start_item_capacity("key_data_cd"), None);
    }

    #[test]
    fn infinite_cases() {
        assert!(start_grant_spent_under_infinite("ammo_trap", true));
        assert!(!start_grant_spent_under_infinite("ammo_trap", false));
        assert!(!start_grant_spent_under_infinite("ammo_cells", true));
    }
}

#[cfg(test)]
mod item_tests {
    use super::*;

    #[test]
    fn start_items_cases() {
        let items =
            parse_q2_start_items("weapon_blaster 1; ammo_bullets 50 ; key_data_cd").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].classname, "weapon_blaster");
        assert_eq!(items[0].count, 1);
        assert_eq!(items[2].classname, "key_data_cd");
        assert_eq!(items[2].count, 1);
        assert!(parse_q2_start_items("").unwrap().is_empty());
        assert!(parse_q2_start_items("bad-name!").is_err());
        assert!(parse_q2_start_items("item 99999999999999999999").is_err());
    }

    #[test]
    fn start_items_parseint_trailing_junk() {
        // JS parseInt ignores trailing junk: "12abc" -> 12, "12.9" -> 12.
        let items = parse_q2_start_items("ammo_bullets 12abc").unwrap();
        assert_eq!(items[0].count, 12);
        let items = parse_q2_start_items("ammo_bullets 12.9").unwrap();
        assert_eq!(items[0].count, 12);
        let items = parse_q2_start_items("ammo_bullets 0x10").unwrap();
        assert_eq!(items[0].count, 0); // radix 10 stops at 'x'
        let items = parse_q2_start_items("ammo_bullets  50  junk").unwrap();
        assert_eq!(items[0].count, 50);
        // no-digit prefix is an error
        assert!(parse_q2_start_items("ammo_bullets abc").is_err());
        assert!(parse_q2_start_items("ammo_bullets - 12").is_err());
        // safe-integer boundary
        assert!(parse_q2_start_items("ammo_bullets 9007199254740991").is_ok());
        assert!(parse_q2_start_items("ammo_bullets 9007199254740992").is_err());
        assert!(parse_q2_start_items("ammo_bullets 9007199254740993").is_err());
    }

    #[test]
    fn ammo_cases() {
        assert!(no_infinite_ammo(true, "q2:ammo_trap"));
        assert!(no_infinite_ammo(true, "q2:ammo_tesla"));
        assert!(!no_infinite_ammo(false, "q2:ammo_trap"));
        assert!(!no_infinite_ammo(true, "q2:ammo_cells"));
        let limits = rerelease_ammo_limits("ammo_bullets").unwrap();
        assert_eq!(
            limits,
            Q2AmmoLimits {
                tag: 0,
                capacity: 200,
                bandolier: Some(250),
                pack: Some(300)
            }
        );
        assert_eq!(rerelease_ammo_limits("ammo_trap").unwrap().pack, None);
        assert_eq!(
            rerelease_ammo_limits("ammo_disruptor").unwrap().capacity,
            12
        );
        assert_eq!(rerelease_ammo_limits("nope"), None);
    }

    #[test]
    fn shadow_cases() {
        assert_eq!(shadow_color(0), [1.0, 1.0, 1.0]);
        let c = shadow_color(0x10203040);
        assert!((c[0] - 16.0 / 255.0).abs() < 1e-9 && (c[1] - 32.0 / 255.0).abs() < 1e-9);
        assert!((shadow_cone_cos(180.0) + 1.0).abs() < 1e-9);
        assert_eq!(shadow_lightstyle(None, -1), -1);
        assert_eq!(shadow_lightstyle(Some(4), -1), 4);
        assert!(shadow_visible(0, 0));
        assert!(!shadow_visible(0, 1));
        assert!(!shadow_visible(1, 0));
    }
}
