// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod q12_goldens;
use q12_goldens::EXPECTED;

include!("tests/fixture.rs");

fn kind_name(model: &Q12Model) -> &'static str {
    match model {
        Q12Model::Q1Alias(_) => "q1-mdl",
        Q12Model::Q2Alias(_) => "q2-md2",
        Q12Model::Q1Sprite(_) => "q1-spr",
        Q12Model::Q2Sprite(_) => "q2-sp2",
    }
}

#[test]
fn decode_resource_checks_length() {
    let data = build_mdl();
    let expected = data.len();
    assert!(decode_q12_model_resource("x", expected, &data).is_ok());
    assert!(decode_q12_model_resource("x", expected + 1, &data).is_err());
}

#[test]
fn golden_dispatch() {
    let kinds: Vec<&'static str> = [build_mdl(), build_md2(), build_spr(), build_sp2()]
        .iter()
        .map(|b| kind_name(&parse_q12_model(b, "x").unwrap()))
        .collect();
    assert_eq!(format!("dispatch|{}", kinds.join(",")), EXPECTED[0]);
    let mut bad = build_mdl();
    bad[0] = 0;
    assert!(parse_q12_model(&bad, "x").is_err());
}
