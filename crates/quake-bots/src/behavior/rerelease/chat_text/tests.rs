// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for q1 chat text.
use super::*;
use crate::behavior::rerelease::rng::Xorshift32;
#[test]
fn chat_text_selects_variant() {
    let mut lookup = |key: &str| -> Option<String> { Some(format!("[{}]", key)) };
    let mut rng = Xorshift32::new(7);
    let text = q1_bot_chat_text("$greeting", &mut lookup, &mut rng);
    assert!(text.starts_with('['));
    let mut lookup2 = |_: &str| -> Option<String> { None };
    let mut rng2 = Xorshift32::new(7);
    assert_eq!(q1_bot_chat_text("solo", &mut lookup2, &mut rng2), "solo");
}
