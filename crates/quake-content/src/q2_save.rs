// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 composition save schemas. Pure core of
//! `src/content/composition/q2/save.ts`.

/// Core save schemas (always present).
pub const CORE_SCHEMAS: [&str; 8] = [
    "q2:composition",
    "q2:foundation",
    "q2:items",
    "q2:movers",
    "q2:monsters",
    "q2:weapons",
    "q2:players",
    "q2:base-entities",
];
/// Checkpoint version.
pub const SAVE_VERSION: i32 = 1;
/// Composition schema.
pub const COMPOSITION_SCHEMA: &str = "q2:composition";
/// Match schema.
pub const MATCH_SCHEMA: &str = "q2:match";
/// Expansion schema kinds: monsters + entities per pack.
pub const EXPANSION_KINDS: i32 = 2;

/// Core schema count.
pub fn core_count() -> usize {
    CORE_SCHEMAS.len()
}
/// Schema valid.
pub fn schema_valid(schema: &str) -> bool {
    CORE_SCHEMAS.contains(&schema) || schema == MATCH_SCHEMA
}
/// Expansion schema name.
pub fn expansion_schema(pack: &str, kind: &str) -> String {
    format!("q2:{pack}-{kind}")
}
/// Expected records: core + expansions*2 + optionals.
pub fn record_count(
    expansions: usize,
    missionpack_items: bool,
    rerelease: bool,
    match_present: bool,
) -> usize {
    let mut count = CORE_SCHEMAS.len() + expansions * EXPANSION_KINDS as usize;
    if missionpack_items {
        count += 1;
    }
    if rerelease {
        count += 2;
    }
    if match_present {
        count += 1;
    }
    count
}

#[cfg(test)]
mod q2_save_tests {
    use super::*;

    #[test]
    fn schemas() {
        assert_eq!(CORE_SCHEMAS.len(), 8);
        assert_eq!(core_count(), 8);
        assert!(schema_valid("q2:weapons"));
        assert!(schema_valid("q2:match"));
        assert!(!schema_valid("q2:missing"));
        assert_eq!(COMPOSITION_SCHEMA, "q2:composition");
        assert_eq!(SAVE_VERSION, 1);
    }

    #[test]
    fn expansions() {
        assert_eq!(expansion_schema("xatrix", "monsters"), "q2:xatrix-monsters");
        assert_eq!(record_count(0, false, false, false), 8);
        assert_eq!(record_count(2, true, true, true), 16);
        assert_eq!(EXPANSION_KINDS, 2);
    }
}
