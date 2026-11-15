// SPDX-License-Identifier: GPL-2.0-or-later
//! Team Arena config kernels. Pure core of
//! `app/bootstrap/team-arena-skirmish.ts` (section parsing) and
//! `base-arena-catalog.ts` (arena info parsing). File loading and mount
//! plans stay host-bound.

/// One parsed config section: name plus rows of fields.
type Section = (String, Vec<Vec<String>>);

/// Split a config section into rows of fields. Format:
/// `name { { f1 f2 } { f3 } }` with `{`/`}` token separators.
pub fn parse_sections(text: &str) -> Result<Vec<Section>, String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut index = 0;
    let mut sections: Vec<Section> = Vec::new();
    let next = |index: &mut usize| -> Option<&str> {
        let token = tokens.get(*index).copied();
        *index += 1;
        token
    };
    while index < tokens.len() {
        let section = next(&mut index).unwrap_or("");
        if section.is_empty() {
            break;
        }
        if next(&mut index) != Some("{") {
            return Err(format!("Invalid Team Arena {section} section"));
        }
        let mut rows: Vec<Vec<String>> = Vec::new();
        loop {
            let token = next(&mut index).unwrap_or("");
            if token == "}" {
                break;
            }
            if token != "{" {
                return Err(format!("Invalid Team Arena {section} row"));
            }
            let mut row: Vec<String> = Vec::new();
            loop {
                let field = next(&mut index).unwrap_or("");
                if field == "}" {
                    break;
                }
                if field.is_empty() || field == "{" {
                    return Err(format!("Invalid Team Arena {section} field"));
                }
                row.push(field.to_string());
            }
            rows.push(row);
        }
        sections.push((section.to_lowercase(), rows));
    }
    Ok(sections)
}

/// Parse a base arena catalog text into field maps.
pub fn parse_arena_infos(text: &str) -> Result<Vec<Vec<(String, String)>>, String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut index = 0;
    let mut infos: Vec<Vec<(String, String)>> = Vec::new();
    let next = |index: &mut usize| -> Option<&str> {
        let token = tokens.get(*index).copied();
        *index += 1;
        token
    };
    while index < tokens.len() {
        let token = next(&mut index).unwrap_or("");
        if token.is_empty() {
            break;
        }
        if token != "{" {
            return Err("Malformed base arena definition".to_string());
        }
        let mut fields: Vec<(String, String)> = Vec::new();
        loop {
            let key = next(&mut index).unwrap_or("");
            if key == "}" {
                break;
            }
            if key.is_empty() {
                return Err("Unterminated base arena definition".to_string());
            }
            let value = next(&mut index).unwrap_or("");
            fields.push((key.to_string(), value.to_string()));
        }
        infos.push(fields);
    }
    Ok(infos)
}

/// Team choices from a campaign team map (keys in order).
pub fn team_choices<'a>(teams: &[&'a str]) -> Vec<&'a str> {
    teams.to_vec()
}

#[cfg(test)]
mod team_arena_tests {
    use super::*;

    #[test]
    fn sections() {
        let parsed = parse_sections("maps { { q3dm1 Red Blue } { q3dm2 Blue Red } }").unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "maps");
        assert_eq!(parsed[0].1.len(), 2);
        assert_eq!(parsed[0].1[0], vec!["q3dm1", "Red", "Blue"]);
        assert!(parse_sections("maps { x }").is_err());
        assert!(parse_sections("maps x").is_err());
    }

    #[test]
    fn arenas() {
        let parsed = parse_arena_infos("{ map q3dm1 title Arena1 } { map q3dm2 }").unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0][0], ("map".to_string(), "q3dm1".to_string()));
        assert_eq!(parsed[1][0], ("map".to_string(), "q3dm2".to_string()));
        assert!(parse_arena_infos("map").is_err());
        assert_eq!(team_choices(&["Red", "Blue"]), vec!["Red", "Blue"]);
    }
}
