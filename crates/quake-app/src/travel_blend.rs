// SPDX-License-Identifier: GPL-2.0-or-later
//! App travel + damage-blend kernels. Pure core of `app/bootstrap/q2-travel.ts`
//! and `q2-damage-blend.ts`. Entity/event plumbing stays host-bound.

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// One Q2 travel destination.
#[derive(Debug, Clone, PartialEq)]
pub struct TravelTarget {
    pub kind: String,
    pub name: String,
    pub spawn_point: String,
    pub new_unit: bool,
    pub no_next: Option<Box<TravelTarget>>,
}

/// Parse a Q2 travel chain (`a+b+c`), last destination first.
pub fn parse_q2_travel(expression: &str) -> Result<TravelTarget, String> {
    let parts: Vec<&str> = expression.split('+').collect();
    let mut next: Option<Box<TravelTarget>> = None;
    for &part in parts.iter().rev() {
        if part.is_empty() {
            return Err("Q2 travel has an empty destination".to_string());
        }
        let (level, spawn_point) = match part.find('$') {
            Some(index) => (&part[..index], &part[index + 1..]),
            None => (part, ""),
        };
        let new_unit = level.starts_with('*');
        let name = if new_unit { &level[1..] } else { level };
        if !valid_travel_name(name) {
            return Err(format!("Invalid Q2 travel destination: {name}"));
        }
        if !spawn_point
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(format!("Invalid Q2 spawn point: {spawn_point}"));
        }
        let kind = if name.ends_with(".cin") {
            "cinematic"
        } else if name.ends_with(".pcx") {
            "picture"
        } else if name.ends_with(".dm2") {
            "demo"
        } else {
            "map"
        };
        next = Some(Box::new(TravelTarget {
            kind: kind.to_string(),
            name: name.to_string(),
            spawn_point: spawn_point.to_string(),
            new_unit,
            no_next: next,
        }));
    }
    Ok(*next.ok_or_else(|| "Q2 travel has no destination".to_string())?)
}

fn valid_travel_name(name: &str) -> bool {
    if name.starts_with('/') || name.contains("//") {
        return false;
    }
    let base = name
        .strip_suffix(".cin")
        .or_else(|| name.strip_suffix(".pcx"))
        .or_else(|| name.strip_suffix(".dm2"))
        .unwrap_or(name);
    !base.is_empty()
        && base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-')
}

/// Rebuild the SV_Map next-server command for a travel chain.
pub fn q2_next_server(target: &TravelTarget) -> String {
    if target.no_next.is_none() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cursor = target.no_next.as_ref();
    while let Some(node) = cursor {
        parts.push(format!(
            "{}{}{}",
            if node.new_unit { "*" } else { "" },
            node.name,
            if node.spawn_point.is_empty() {
                String::new()
            } else {
                format!("${}", node.spawn_point)
            }
        ));
        cursor = node.no_next.as_ref();
    }
    let expression = parts.join("+");
    let _ = parse_q2_travel(&expression).expect("rebuilt travel parses");
    format!("gamemap \"{expression}\"")
}

/// Damage-blend interpolation: `before + fround(fround(after - before) * fraction)`.
pub fn blend_component(before: f64, after: f64, fraction: f64) -> f64 {
    f(before + f(f(after - before) * fraction))
}

/// Damage-blend byte conversion: `trunc(fround(value * 255)) & 255) / 255`.
pub fn blend_byte(value: f64) -> f64 {
    (f(value * 255.0).trunc() as i64 & 255) as f64 / 255.0
}

/// Damage vignette inner distance: `trunc(min(w, h) * min(fraction, 0.5))`.
pub fn vignette_distance(width: f64, height: f64, fraction: f64) -> f64 {
    f(width.min(height) * f(fraction.min(0.5))).trunc()
}

/// Damage vignette vertex: NDC from pixel coords.
pub fn blend_vertex(x: f64, y: f64, width: f64, height: f64) -> (f64, f64) {
    ((2.0 * x) / width - 1.0, 1.0 - (2.0 * y) / height)
}

/// Vignette frame indices (24 entries with inner quad).
pub const VIGNETTE_INDICES: [i32; 24] = [
    0, 5, 4, 0, 1, 5, 1, 6, 5, 1, 2, 6, 6, 2, 3, 6, 3, 7, 0, 7, 3, 0, 4, 7,
];
