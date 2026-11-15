// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the Q3 hardware port.

use super::*;
#[path = "tests/q3_hardware_goldens.rs"]
mod q3_hardware_goldens;

#[test]
fn q3_hardware_oracle() {
    let effect = Q3EffectHardware::new(Box::new(|| "ragepro"));
    let effect_gen = Q3EffectHardware::new(Box::new(|| "generic"));
    let observed: Vec<(String, String)> = vec![
        (
            "hw-voodoo".into(),
            q3_hardware("3Dfx Voodoo Banshee").to_string(),
        ),
        (
            "hw-ragero".into(),
            q3_hardware("ATI Rage Pro 128").to_string(),
        ),
        (
            "hw-ragepro".into(),
            q3_hardware("RAGEPRO Turbo").to_string(),
        ),
        (
            "hw-permedia".into(),
            q3_hardware("TI Permedia2").to_string(),
        ),
        ("hw-riva".into(), q3_hardware("RIVA 128").to_string()),
        ("hw-generic".into(), q3_hardware("GeForce RTX").to_string()),
        ("hw-empty".into(), q3_hardware("").to_string()),
        ("num-0".into(), q3_hardware_number("generic").to_string()),
        ("num-1".into(), q3_hardware_number("3dfx").to_string()),
        ("num-2".into(), q3_hardware_number("riva128").to_string()),
        ("num-3".into(), q3_hardware_number("ragepro").to_string()),
        ("num-4".into(), q3_hardware_number("permedia2").to_string()),
        (
            "effect-rage".into(),
            format!("{}/{}", effect.hardware(), effect.hardware_type()),
        ),
        (
            "effect-gen".into(),
            format!("{}/{}", effect_gen.hardware(), effect_gen.hardware_type()),
        ),
    ];
    assert_eq!(observed.len(), q3_hardware_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(q3_hardware_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
