// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player index kernels. Pure core of
//! `src/content/q2/base/player/index.ts` (userinfo parsing and admission
//! types). The `Q2Players` class lifecycle stays host-bound.

/// Parse Quake userinfo into key/value pairs (first occurrence wins).
pub fn q2_userinfo(source: &str) -> Vec<(String, String)> {
    let stripped = source.strip_prefix('\\').unwrap_or(source);
    let tokens: Vec<&str> = stripped.split('\\').collect();
    let mut result: Vec<(String, String)> = Vec::new();
    let mut index = 0;
    while index + 1 < tokens.len() {
        let key = tokens[index];
        let value = tokens[index + 1];
        if !result.iter().any(|(k, _)| k == key) {
            result.push((key.to_string(), value.to_string()));
        }
        index += 2;
    }
    result
}

/// Userinfo integer read (parseInt base 10, NaN -> 0).
pub fn info_number(value: Option<&str>) -> i32 {
    value.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0)
}

/// Connection admission result.
#[derive(Debug, Clone, PartialEq)]
pub enum Connection {
    Allowed { userinfo: String },
    Refused { userinfo: String, reason: String },
}

/// Player admission request.
#[derive(Debug, Clone, PartialEq)]
pub struct Admission {
    pub slot: usize,
    pub userinfo: String,
    pub initialize_inventory: bool,
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
}

/// Intermission state.
#[derive(Debug, Clone, PartialEq)]
pub enum Intermission {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
    },
}

#[cfg(test)]
mod player_index_tests {
    use super::*;

    #[test]
    fn userinfo() {
        let pairs = q2_userinfo("\\name\\Foo\\dm\\1\\skin\\male");
        assert_eq!(
            pairs,
            vec![
                ("name".to_string(), "Foo".to_string()),
                ("dm".to_string(), "1".to_string()),
                ("skin".to_string(), "male".to_string()),
            ]
        );
        // First occurrence wins.
        let pairs = q2_userinfo("\\name\\A\\name\\B");
        assert_eq!(pairs, vec![("name".to_string(), "A".to_string())]);
        // No leading backslash also parses.
        let pairs = q2_userinfo("name\\Foo");
        assert_eq!(pairs, vec![("name".to_string(), "Foo".to_string())]);
        assert!(q2_userinfo("").is_empty());
        assert_eq!(info_number(Some("42")), 42);
        assert_eq!(info_number(Some("abc")), 0);
        assert_eq!(info_number(None), 0);
        assert_eq!(info_number(Some("0")), 0);
    }

    #[test]
    fn admission() {
        let admitted = Admission {
            slot: 3,
            userinfo: "\\name\\X".to_string(),
            initialize_inventory: true,
            use_q2_weapons: true,
            use_q2_inventory: false,
        };
        assert_eq!(admitted.slot, 3);
        let connection = Connection::Allowed {
            userinfo: "\\name\\X".to_string(),
        };
        assert!(matches!(connection, Connection::Allowed { .. }));
        let refused = Connection::Refused {
            userinfo: String::new(),
            reason: "full".to_string(),
        };
        assert!(matches!(refused, Connection::Refused { ref reason, .. } if reason == "full"));
        let game = Intermission::Playing;
        assert!(matches!(game, Intermission::Playing));
        let over = Intermission::Intermission {
            map: "q2dm1".to_string(),
            started: 5.0,
            exit: true,
        };
        assert!(matches!(over, Intermission::Intermission { map, .. } if map == "q2dm1"));
    }
}
