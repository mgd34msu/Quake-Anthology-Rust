// SPDX-License-Identifier: GPL-2.0-or-later
//! Base arena catalog.
//! Port of `src/app/bootstrap/base-arena-catalog.ts`
//! (`parseBaseArenaCatalog`, `baseArenaForMap`, `readBaseArenaCatalog` info
//! parsing). The arena info parser uses COM_Parse-style tokenization.

/// One arena entry.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseArena {
    pub number: i64,
    pub map: String,
    pub title: String,
    pub bots: Vec<String>,
    pub special: String,
    pub selection: i64,
    pub frag_limit: i64,
    pub time_limit: i64,
}

/// The arena catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseArenaCatalog {
    pub arenas: Vec<BaseArena>,
    pub regular_count: i64,
    pub tier_count: i64,
}

/// Tokenize COM_Parse-style text: whitespace separates, quotes merge,
/// `{` and `}` are standalone tokens outside quotes.
pub fn common_parse_tokens(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' || b == b'}' {
            tokens.push((b as char).to_string());
            i += 1;
            continue;
        }
        if b == b'"' {
            let mut token = String::new();
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                token.push(bytes[i] as char);
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            tokens.push(token);
            continue;
        }
        let mut token = String::new();
        while i < bytes.len() {
            let c = bytes[i];
            if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b'"' || c == b'{' || c == b'}' {
                break;
            }
            token.push(c as char);
            i += 1;
        }
        tokens.push(token);
    }
    tokens
}

/// Parse arena info blocks into key/value rows.
pub fn arena_infos_from_text(text: &str) -> Result<Vec<Vec<(String, String)>>, String> {
    let tokens = common_parse_tokens(text);
    let mut infos = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        if token.is_empty() {
            break;
        }
        if token != "{" {
            return Err("Malformed base arena definition".to_string());
        }
        i += 1;
        let mut fields: Vec<(String, String)> = Vec::new();
        loop {
            if i >= tokens.len() {
                return Err("Unterminated base arena definition".to_string());
            }
            let key = tokens[i].clone();
            i += 1;
            if key == "}" {
                break;
            }
            let value = if i < tokens.len() {
                let v = tokens[i].clone();
                i += 1;
                if v.is_empty() {
                    "<NULL>".to_string()
                } else {
                    v
                }
            } else {
                "<NULL>".to_string()
            };
            fields.push((key, value));
        }
        infos.push(fields);
    }
    Ok(infos)
}

fn field<'a>(row: &'a [(String, String)], key: &str) -> Option<&'a str> {
    row.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Build the catalog from parsed info rows.
///
/// Arenas without a usable map name are skipped, as in UI_LoadArenas.
pub fn catalog_from_infos(infos: &[Vec<(String, String)>]) -> BaseArenaCatalog {
    let rows: Vec<&Vec<(String, String)>> = infos
        .iter()
        .filter(|row| field(row, "type").is_some_and(|t| t.contains("single")))
        .filter(|row| {
            field(row, "map")
                .map(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-'))
                .unwrap_or(false)
        })
        .collect();
    let non_special = infos
        .iter()
        .filter(|row| field(row, "type").is_some_and(|t| t.contains("single")))
        .filter(|row| {
            field(row, "map")
                .map(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-'))
                .unwrap_or(false)
        })
        .filter(|row| field(row, "special").is_none())
        .count() as i64;
    let regular_count = (non_special / 4) * 4;
    let mut single = 0;
    let mut special_number = regular_count;
    let mut arenas = Vec::new();
    for row in &rows {
        let special = field(row, "special").unwrap_or("");
        let number = if special.is_empty() {
            let n = single;
            single += 1;
            n
        } else {
            let n = special_number;
            special_number += 1;
            n
        };
        let name = field(row, "map").unwrap_or("");
        let frag: i64 = field(row, "fraglimit").unwrap_or("0").parse().unwrap_or(0);
        let time: i64 = field(row, "timelimit").unwrap_or("0").parse().unwrap_or(0);
        let selection = match special.to_lowercase().as_str() {
            "training" => -4,
            "final" => regular_count,
            _ => number,
        };
        let bots: Vec<String> = field(row, "bots")
            .unwrap_or("")
            .split_whitespace()
            .map(|b| b.to_string())
            .collect();
        arenas.push(BaseArena {
            number,
            map: format!("maps/{name}.bsp"),
            title: field(row, "longname").unwrap_or(name).to_string(),
            bots,
            special: special.to_string(),
            selection,
            frag_limit: if frag == 0 && time == 0 { 10 } else { frag },
            time_limit: time,
        });
    }
    BaseArenaCatalog {
        arenas,
        regular_count,
        tier_count: regular_count / 4,
    }
}

/// Parse catalog text files.
pub fn parse_base_arena_catalog(texts: &[&str]) -> Result<BaseArenaCatalog, String> {
    let mut infos: Vec<Vec<(String, String)>> = Vec::new();
    for text in texts {
        infos.extend(arena_infos_from_text(text)?);
    }
    Ok(catalog_from_infos(&infos))
}

/// Find the arena for a map path.
pub fn base_arena_for_map(catalog: &BaseArenaCatalog, map: &str) -> Result<BaseArena, String> {
    let path = map
        .to_lowercase()
        .strip_prefix("maps/")
        .unwrap_or(&map.to_lowercase())
        .strip_suffix(".bsp")
        .unwrap_or(map.to_lowercase().strip_prefix("maps/").unwrap_or(&map.to_lowercase()))
        .to_string();
    catalog
        .arenas
        .iter()
        .find(|row| row.map.to_lowercase() == format!("maps/{path}.bsp"))
        .cloned()
        .ok_or_else(|| format!("No authored single-player arena for {map}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arena(map: &str, extra: &str) -> String {
        format!("{{ type \"single\" map {map} {extra} }}")
    }

    #[test]
    fn parses_info_blocks() {
        let infos = arena_infos_from_text(&arena("q3dm1", "longname \"First\"")).unwrap();
        assert_eq!(infos.len(), 1);
        assert_eq!(field(&infos[0], "map"), Some("q3dm1"));
        assert_eq!(field(&infos[0], "longname"), Some("First"));
    }

    #[test]
    fn catalog_numbers_regular_then_special() {
        let text = format!(
            "{}{}{}{}{}",
            arena("a1", ""),
            arena("a2", ""),
            arena("a3", ""),
            arena("a4", ""),
            arena("a5", "special training"),
        );
        let catalog = parse_base_arena_catalog(&[&text]).unwrap();
        assert_eq!(catalog.regular_count, 4);
        assert_eq!(catalog.tier_count, 1);
        assert_eq!(catalog.arenas.len(), 5);
        assert_eq!(catalog.arenas[4].selection, -4);
        assert_eq!(catalog.arenas[0].frag_limit, 10);
    }

    #[test]
    fn fraglimit_overrides_default() {
        let text = arena("a1", "fraglimit 5");
        let catalog = parse_base_arena_catalog(&[&text]).unwrap();
        assert_eq!(catalog.arenas[0].frag_limit, 5);
    }

    #[test]
    fn non_single_and_bad_map_skipped() {
        let text = format!(
            "{}{}",
            "{ type team map q3dm1 }",
            "{ type single map \"bad name!\" }",
        );
        let catalog = parse_base_arena_catalog(&[&text]).unwrap();
        assert_eq!(catalog.arenas.len(), 0);
    }

    #[test]
    fn lookup_by_map() {
        let text = arena("q3dm1", "");
        let catalog = parse_base_arena_catalog(&[&text]).unwrap();
        let arena = base_arena_for_map(&catalog, "maps/q3dm1.bsp").unwrap();
        assert_eq!(arena.map, "maps/q3dm1.bsp");
        assert!(base_arena_for_map(&catalog, "maps/missing.bsp").is_err());
    }
}
