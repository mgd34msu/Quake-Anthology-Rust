// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod norm_goldens;
use norm_goldens::EXPECTED;

#[test]
fn golden_normals() {
    assert_eq!(ALIAS_NORMALS.len(), 162);
    assert_eq!(format!("anorm|{}:{}", ALIAS_NORMALS.len(), [decode_alias_normal(5).unwrap().x, decode_alias_normal(5).unwrap().y, decode_alias_normal(5).unwrap().z].iter().map(|v| if *v == 0.0 { "0.00000000000000" } else { format!("{:?}", v) }).collect::<Vec<_>>().join(",")), EXPECTED[1]);
    assert!(decode_alias_normal(162).is_err());
    assert!(decode_alias_normal(-1).is_err());
}
