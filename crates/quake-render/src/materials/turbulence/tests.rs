// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::collections::HashMap;

mod turbulence_goldens;
use turbulence_goldens::OBS;

fn js_num(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value:?}");
        text
    }
}

#[test]
fn goldens_match() {
    let cases: Vec<(&str, f64, bool)> = vec![
        ("p0-q1", 0.0, false),
        ("p05-q1", 0.5, false),
        ("p1-q2", 1.0, true),
        #[allow(clippy::approx_constant)]
        ("p314-q2", 3.14, true),
        ("p100-q1", 100.0, false),
        ("pm1-q2", -1.0, true),
        ("p2pi-q1", std::f64::consts::TAU, false),
    ];
    let mut observed: HashMap<String, String> = HashMap::new();
    for (key, phase, q2) in &cases {
        observed.insert(
            key.to_string(),
            format!(
                "{},{},{}",
                js_num(*phase),
                if *q2 { "q2" } else { "q1" },
                js_num(source_turbulence(*phase, *q2))
            ),
        );
    }
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}
