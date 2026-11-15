// SPDX-License-Identifier: GPL-2.0-or-later
//! q2proto solid box encoding; solid box encoding follows negotiated
//! protocol and game API.
//! Port of `src/network/q2/solid.ts`.

use quake_contracts::protocol::{Q2ProtocolIdentity, Q2SolidEncoding};

#[path = "solid_goldens.rs"]
mod solid_goldens;

pub fn q2_solid_encoding(protocol: &Q2ProtocolIdentity, extended_game: bool) -> Q2SolidEncoding {
    match protocol {
        Q2ProtocolIdentity::Q2Classic { .. } => Q2SolidEncoding::Short,
        Q2ProtocolIdentity::Q2R1Q2 { revision, .. } => {
            if *revision >= 1905 {
                Q2SolidEncoding::R1Q2
            } else {
                Q2SolidEncoding::Short
            }
        }
        Q2ProtocolIdentity::Q2Q2Pro { .. } => {
            if extended_game {
                Q2SolidEncoding::Q2ProV2
            } else {
                Q2SolidEncoding::R1Q2
            }
        }
        _ => Q2SolidEncoding::Q2ProV2,
    }
}

fn clamp(value: f64, minimum: f64, maximum: f64) -> i64 {
    (value.trunc() as i64).clamp(minimum as i64, maximum as i64)
}

pub fn pack_q2_solid(min: (f64, f64, f64), max: (f64, f64, f64), encoding: Q2SolidEncoding) -> u32 {
    match encoding {
        Q2SolidEncoding::Short => {
            ((clamp(max.0 / 8.0, 1.0, 31.0) as u32)
                | ((clamp(-min.2 / 8.0, 1.0, 31.0) as u32) << 5)
                | ((clamp((max.2 + 32.0) / 8.0, 1.0, 63.0) as u32) << 10)) as u32
        }
        Q2SolidEncoding::R1Q2 => {
            (clamp(max.0, 1.0, 255.0) as u32
                | ((clamp(-min.2, 0.0, 255.0) as u32) << 8)
                | (((max.2 + 32768.0) as f32 as f64).trunc() as u32).clamp(0, 65535) << 16)
                as u32
        }
        Q2SolidEncoding::Q2ProV2 => {
            (clamp(max.0, 1.0, 255.0) as u32
                | ((clamp(max.1, 1.0, 255.0) as u32) << 8)
                | ((clamp(-min.2, 0.0, 255.0) as u32) << 16)
                | (((max.2 + 32.0) as f32 as f64).trunc() as u32).clamp(0, 255) << 24)
                as u32
        }
    }
}

pub fn unpack_q2_solid(
    solid: u32,
    encoding: Q2SolidEncoding,
) -> ((f64, f64, f64), (f64, f64, f64)) {
    let x = if encoding == Q2SolidEncoding::Short {
        (solid & 31) * 8
    } else {
        solid & 255
    };
    let y = if encoding == Q2SolidEncoding::Q2ProV2 {
        (solid >> 8) & 255
    } else {
        x
    };
    let down = match encoding {
        Q2SolidEncoding::Short => ((solid >> 5) & 31) * 8,
        Q2SolidEncoding::R1Q2 => (solid >> 8) & 255,
        Q2SolidEncoding::Q2ProV2 => (solid >> 16) & 255,
    };
    let up: i64 = match encoding {
        Q2SolidEncoding::Short => ((solid >> 10) & 63) as i64 * 8 - 32,
        Q2SolidEncoding::R1Q2 => ((solid >> 16) & 65535) as i64 - 32768,
        Q2SolidEncoding::Q2ProV2 => ((solid >> 24) & 255) as i64 - 32,
    };
    (
        (
            -(x as i64) as f64,
            -(y as i64) as f64,
            -(down as i64) as f64,
        ),
        (x as f64, y as f64, up as f64),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds_text(min: (f64, f64, f64), max: (f64, f64, f64)) -> String {
        format!(
            "{},{},{};{},{},{}",
            min.0, min.1, min.2, max.0, max.1, max.2
        )
    }

    fn run_case(case: &solid_goldens::SolidCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let boxes: [(&str, (f64, f64, f64), (f64, f64, f64)); 5] = [
            ("player", (-16.0, -16.0, -24.0), (16.0, 16.0, 48.0)),
            ("unit", (-8.0, -8.0, -8.0), (8.0, 8.0, 8.0)),
            ("big", (-100.0, -100.0, -64.0), (100.0, 100.0, 64.0)),
            ("flat", (0.0, 0.0, 0.0), (0.0, 0.0, 0.0)),
            ("negative", (-70.7, -12.5, -56.3), (70.7, 12.5, -8.2)),
        ];
        match case.name {
            "encoding" => {
                let protocols: [(&str, Q2ProtocolIdentity, bool); 10] = [
                    (
                        "classic-v34",
                        Q2ProtocolIdentity::Q2Classic { version: 34 },
                        false,
                    ),
                    (
                        "r1q2-1903",
                        Q2ProtocolIdentity::Q2R1Q2 {
                            version: 35,
                            revision: 1903,
                        },
                        false,
                    ),
                    (
                        "r1q2-1904",
                        Q2ProtocolIdentity::Q2R1Q2 {
                            version: 35,
                            revision: 1904,
                        },
                        false,
                    ),
                    (
                        "r1q2-1905",
                        Q2ProtocolIdentity::Q2R1Q2 {
                            version: 35,
                            revision: 1905,
                        },
                        false,
                    ),
                    (
                        "q2pro",
                        Q2ProtocolIdentity::Q2Q2Pro {
                            version: 36,
                            revision: 10,
                        },
                        false,
                    ),
                    (
                        "q2pro-ext",
                        Q2ProtocolIdentity::Q2Q2Pro {
                            version: 36,
                            revision: 10,
                        },
                        true,
                    ),
                    (
                        "rerelease",
                        Q2ProtocolIdentity::Q2Rerelease { version: 1038 },
                        false,
                    ),
                    ("kex", Q2ProtocolIdentity::Q2Kex { version: 2023 }, false),
                    (
                        "kex-demo",
                        Q2ProtocolIdentity::Q2KexDemo { version: 2022 },
                        false,
                    ),
                    (
                        "private-classic",
                        Q2ProtocolIdentity::Q2PrivateClassic { version: 4038 },
                        false,
                    ),
                ];
                for (key, protocol, extended) in protocols {
                    let name = match q2_solid_encoding(&protocol, extended) {
                        Q2SolidEncoding::Short => "short",
                        Q2SolidEncoding::R1Q2 => "r1q2",
                        Q2SolidEncoding::Q2ProV2 => "q2pro-v2",
                    };
                    obs.push((key.to_string(), name.to_string()));
                }
            }
            "pack-short" | "pack-r1q2" | "pack-q2pro-v2" => {
                let encoding = match case.name {
                    "pack-short" => Q2SolidEncoding::Short,
                    "pack-r1q2" => Q2SolidEncoding::R1Q2,
                    _ => Q2SolidEncoding::Q2ProV2,
                };
                for (key, min, max) in boxes {
                    obs.push((
                        key.to_string(),
                        pack_q2_solid(min, max, encoding).to_string(),
                    ));
                }
            }
            "roundtrip-short" | "roundtrip-r1q2" | "roundtrip-q2pro-v2" => {
                let encoding = match case.name {
                    "roundtrip-short" => Q2SolidEncoding::Short,
                    "roundtrip-r1q2" => Q2SolidEncoding::R1Q2,
                    _ => Q2SolidEncoding::Q2ProV2,
                };
                for (key, min, max) in boxes {
                    let solid = pack_q2_solid(min, max, encoding);
                    let (out_min, out_max) = unpack_q2_solid(solid, encoding);
                    obs.push((key.to_string(), bounds_text(out_min, out_max)));
                }
            }
            "unpack" => {
                let inputs: [(&str, u32, Q2SolidEncoding); 6] = [
                    ("zero-short", 0, Q2SolidEncoding::Short),
                    ("zero-r1q2", 0, Q2SolidEncoding::R1Q2),
                    ("zero-q2pro", 0, Q2SolidEncoding::Q2ProV2),
                    ("max-short", 0x1fffff, Q2SolidEncoding::Short),
                    ("max-r1q2", 0xffffffff, Q2SolidEncoding::R1Q2),
                    ("some-q2pro", 0x12345678, Q2SolidEncoding::Q2ProV2),
                ];
                for (key, solid, encoding) in inputs {
                    let (min, max) = unpack_q2_solid(solid, encoding);
                    obs.push((key.to_string(), bounds_text(min, max)));
                }
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn q2_solid_goldens() {
        for &case in solid_goldens::SOLID_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "solid case {}", case.name);
        }
    }
}
