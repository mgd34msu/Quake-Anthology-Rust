// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 travel expression parsing.
//! Port of `parseQ2Travel` and `q2NextServerCommand` in
//! `src/app/bootstrap/q2-travel.ts`.

/// One destination in a travel expression.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TravelTarget {
    /// `"map"`, `"cinematic"`, `"picture"` or `"demo"`.
    pub kind: &'static str,
    /// Destination name.
    pub name: String,
    /// Spawn point after `$`.
    pub spawn_point: String,
    /// Whether the name begins with `*`.
    pub new_unit: bool,
    /// Remaining destinations.
    pub next: Option<Box<Q2TravelTarget>>,
}

fn is_name_char(value: u8) -> bool {
    value.is_ascii_alphanumeric() || matches!(value, b'_' | b'/' | b'-')
}

fn is_spawn_char(value: u8) -> bool {
    value.is_ascii_alphanumeric() || matches!(value, b'_' | b'-')
}

/// Parse a travel expression.
pub fn parse_q2_travel(expression: &str) -> Result<Q2TravelTarget, String> {
    let parts: Vec<&str> = expression.split('+').collect();
    let mut next: Option<Box<Q2TravelTarget>> = None;
    if parts.is_empty() {
        return Err("Q2 travel has no destination".to_string());
    }
    for part in parts.iter().rev() {
        if part.is_empty() {
            return Err("Q2 travel has an empty destination".to_string());
        }
        let (level, spawn_point) = match part.find('$') {
            Some(index) => (&part[..index], part[index + 1..].to_string()),
            None => (*part, String::new()),
        };
        let new_unit = level.starts_with('*');
        let name = if new_unit { &level[1..] } else { level };
        let body = name
            .strip_suffix(".cin")
            .or_else(|| name.strip_suffix(".pcx"))
            .or_else(|| name.strip_suffix(".dm2"))
            .unwrap_or(name);
        if body.is_empty()
            || !body.bytes().all(is_name_char)
            || name.starts_with('/')
            || name.contains("//")
        {
            return Err(format!("Invalid Q2 travel destination: {name}"));
        }
        if !spawn_point.bytes().all(is_spawn_char) {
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
        next = Some(Box::new(Q2TravelTarget {
            kind,
            name: name.to_string(),
            spawn_point,
            new_unit,
            next,
        }));
    }
    match next {
        Some(target) => Ok(*target),
        None => Err("Q2 travel has no destination".to_string()),
    }
}

/// The authored next-server command for a travel target.
pub fn q2_next_server_command(target: &Q2TravelTarget) -> String {
    if target.next.is_none() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut next = target.next.as_deref();
    while let Some(current) = next {
        let mut part = String::new();
        if current.new_unit {
            part.push('*');
        }
        part.push_str(&current.name);
        if !current.spawn_point.is_empty() {
            part.push('$');
            part.push_str(&current.spawn_point);
        }
        parts.push(part);
        next = current.next.as_deref();
    }
    let expression = parts.join("+");
    parse_q2_travel(&expression).expect("expression reparses");
    format!("gamemap \"{expression}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_kinds() {
        let map = parse_q2_travel("base1").expect("map");
        assert_eq!(map.kind, "map");
        assert_eq!(map.name, "base1");
        assert!(!map.new_unit);
        let unit = parse_q2_travel("*base2$start").expect("unit");
        assert!(unit.new_unit);
        assert_eq!(unit.name, "base2");
        assert_eq!(unit.spawn_point, "start");
        assert_eq!(parse_q2_travel("logo.cin").expect("cin").kind, "cinematic");
        assert_eq!(parse_q2_travel("logo.pcx").expect("pcx").kind, "picture");
        assert_eq!(parse_q2_travel("game.dm2").expect("dm2").kind, "demo");
    }

    #[test]
    fn parses_chained() {
        let target = parse_q2_travel("*base1+base2$checkpoint").expect("chain");
        assert_eq!(target.name, "base1");
        let second = target.next.expect("second");
        assert_eq!(second.name, "base2");
        assert_eq!(second.spawn_point, "checkpoint");
        assert!(second.next.is_none());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_q2_travel("").is_err());
        assert!(parse_q2_travel("base1++base2").is_err());
        assert!(parse_q2_travel("/base1").is_err());
        assert!(parse_q2_travel("base//1").is_err());
        assert!(parse_q2_travel("base 1").is_err());
        assert!(parse_q2_travel("base1$bad point").is_err());
    }

    #[test]
    fn next_server_command() {
        let target = parse_q2_travel("*base1+base2$checkpoint").expect("chain");
        assert_eq!(
            q2_next_server_command(&target),
            "gamemap \"base2$checkpoint\""
        );
        let single = parse_q2_travel("base1").expect("single");
        assert_eq!(q2_next_server_command(&single), "");
    }
}
