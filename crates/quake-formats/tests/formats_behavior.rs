// SPDX-License-Identifier: GPL-2.0-or-later
//! Format parser tests for entity lumps and BSP header classification.

use quake_formats::{classify_bsp, parse_q1_entities, q1_entity_value, BspKind};

#[test]
fn classify_bsp_recognizes_q1_q2_q3_headers_and_rejects_garbage() {
    let mut q1 = vec![0u8; 64];
    q1[0..4].copy_from_slice(&29u32.to_le_bytes());
    assert_eq!(classify_bsp(&q1).expect("q1"), BspKind::Q1);

    let mut q2 = vec![0u8; 64];
    q2[0..4].copy_from_slice(b"IBSP");
    q2[4..8].copy_from_slice(&38u32.to_le_bytes());
    assert_eq!(classify_bsp(&q2).expect("q2"), BspKind::Q2);

    let mut q3 = vec![0u8; 64];
    q3[0..4].copy_from_slice(b"IBSP");
    q3[4..8].copy_from_slice(&46u32.to_le_bytes());
    assert_eq!(classify_bsp(&q3).expect("q3"), BspKind::Q3);

    assert!(classify_bsp(b"NOPE1234").is_err());
    assert!(classify_bsp(b"short").is_err());
}

#[test]
fn parse_q1_entities_extracts_properties_and_handles_comments() {
    let text = r#"
// level entities
{
"classname" "worldspawn"
"message" "the Slipgate Complex"
}
{
"classname" "info_player_start"
"origin" "480 -352 88"
"angle" "90"
}
"#;
    let entities = parse_q1_entities(text).expect("parse entities");
    assert_eq!(entities.len(), 2);
    assert_eq!(
        q1_entity_value(&entities[0], "message"),
        Some("the Slipgate Complex")
    );
    assert_eq!(
        q1_entity_value(&entities[1], "classname"),
        Some("info_player_start")
    );
    assert_eq!(q1_entity_value(&entities[1], "origin"), Some("480 -352 88"));
    assert_eq!(q1_entity_value(&entities[1], "angle"), Some("90"));
}
