// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease blockparse.
use super::*;
#[test]
fn parses_skill_block() {
    let result = parse_blocks("skill practice\n{\n  aiming.max_acceleration 360\n}\n");
    assert_eq!(result.errors.len(), 0);
    assert_eq!(result.blocks.len(), 1);
    assert_eq!(result.blocks[0].header, vec!["skill", "practice"]);
    assert_eq!(result.blocks[0].fields[0].key, "aiming.max_acceleration");
    assert_eq!(
        field_number(&result.blocks[0].fields[0].values),
        Some(360.0)
    );
    assert_eq!(
        field_flag_list(&["melee".to_string(), "|".to_string(), "starting".to_string()]),
        vec!["melee", "starting"]
    );
}
