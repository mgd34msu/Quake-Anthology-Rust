// SPDX-License-Identifier: GPL-2.0-or-later

use super::output_gamma_table;

#[test]
fn gamma_table_cases() {
    assert_eq!(
        output_gamma_table(0.0),
        Err("Output gamma must be between 0.5 and 3".to_string())
    );
    assert_eq!(
        output_gamma_table(3.5),
        Err("Output gamma must be between 0.5 and 3".to_string())
    );
    assert!(output_gamma_table(f64::NAN).is_err());
    // Janus null at exactly 1.
    assert_eq!(output_gamma_table(1.0), Ok(None));
    // 2.0 builds a table; spot-check the contents via the direct palette fn.
    let table = output_gamma_table(2.0).unwrap().unwrap();
    assert_eq!(table.len(), 256);
    let direct =
        quake_formats::palette::build_gamma_table(quake_formats::palette::GammaProfile::Q3 {
            gamma: 2.0,
            intensity: 1.0,
            overbright_bits: 0,
            only_gamma: true,
        })
        .unwrap();
    assert_eq!(table, direct);
}
