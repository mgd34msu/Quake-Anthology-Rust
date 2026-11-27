// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary weapon profiles.
//! Pure digest-gated data of `src/compat/q2/native-primary-weapon-profile.ts`:
//! per-build dispatchers, decision regions, animation/timer fields,
//! and delay/damage evaluations. Decisions and tests are stored compactly.

use crate::native_primary_player_profile::{XATRIX_1998_DIGEST, XATRIX_DIGEST};
use crate::native_primary_profiles::{Abi, Region, RERELEASE_DIGEST};

/// Record field with scalar encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub record: &'static str,
    pub offset: i64,
    pub encoding: &'static str,
}

/// Decision region: entry/join plus fields with clear masks.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub entry: i64,
    pub join: i64,
    pub fields: Vec<(Field, i64)>,
}

/// Scalar test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Test {
    pub field: Field,
    pub value: i64,
}

/// Delay/damage evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Evaluate {
    SourceFlag { factors: (f64, f64) },
    SourceAnimation { entry: i64, baseline_ms: i64 },
    SourceResult { entry: i64 },
}

/// Weapon profile.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponProfile {
    pub digest: &'static str,
    pub abi: Abi,
    pub dispatcher_rva: i64,
    pub decisions: Vec<Decision>,
    pub committed_input: Vec<Vec<Test>>,
    pub spawn_entry: i64,
    pub spawn_accepted: Vec<Test>,
    pub active: Vec<Test>,
    pub continuations: Vec<Vec<Test>>,
    pub time_address: i64,
    pub time_encoding: &'static str,
    pub time_milliseconds: i64,
    pub entity_client: i64,
    pub entity_water: Field,
    pub entity_view_height: Field,
    pub entity_max_health: Field,
    pub client_byte_length: i64,
    pub client_view_angles: i64,
    pub client_buttons: Field,
    pub client_latched: Field,
    pub attack_entry: i64,
    pub attack_skips: Vec<Region>,
    pub animation_frame: Field,
    pub animation_end: Field,
    pub animation_priority: Field,
    pub animation_duck: Field,
    pub animation_run: Field,
    pub delay_flag: Field,
    pub delay_region: Region,
    pub delay_evaluate: Evaluate,
    pub damage_address: Option<i64>,
    pub damage_encoding: Option<&'static str>,
    pub damage_factors: Option<(f64, f64)>,
    pub damage_region: Option<Region>,
    pub damage_entry: Option<i64>,
    pub damage_result: Option<&'static str>,
}

fn decisions(rows: &[(i64, i64, &[Field], i64)]) -> Vec<Decision> {
    rows.iter()
        .map(|(entry, join, fields, mask)| Decision {
            entry: *entry,
            join: *join,
            fields: fields.iter().map(|field| (*field, *mask)).collect(),
        })
        .collect()
}

fn test(record: &'static str, offset: i64, encoding: &'static str, value: i64) -> Test {
    Test {
        field: Field {
            record,
            offset,
            encoding,
        },
        value,
    }
}

/// `nativePrimaryWeaponProfile`.
pub fn native_primary_weapon_profile(digest: &str) -> Option<WeaponProfile> {
    let digest: &'static str = match digest {
        XATRIX_DIGEST => XATRIX_DIGEST,
        XATRIX_1998_DIGEST => XATRIX_1998_DIGEST,
        RERELEASE_DIGEST => RERELEASE_DIGEST,
        _ => return None,
    };
    let classic_abi = Abi {
        pointer_bytes: 4,
        is_64: false,
    };
    let retail_abi = Abi {
        pointer_bytes: 8,
        is_64: true,
    };
    match digest {
        XATRIX_DIGEST => {
            let buttons = Field {
                record: "client",
                offset: 0xdcc,
                encoding: "int32",
            };
            let latched = Field {
                record: "client",
                offset: 0xdd4,
                encoding: "int32",
            };
            Some(WeaponProfile {
                digest,
                abi: classic_abi,
                dispatcher_rva: 0x36710,
                decisions: decisions(&[
                    (0x36c96, 0x36ca6, &[buttons, latched], 1),
                    (0x370bd, 0x370ce, &[buttons, latched], 1),
                    (0x3927d, 0x3928e, &[buttons, latched], 1),
                    (0x378f2, 0x378f9, &[buttons], 1),
                    (0x37b28, 0x37b2f, &[buttons], 1),
                    (0x37f6d, 0x37f74, &[buttons], 1),
                    (0x37f97, 0x37f9e, &[buttons], 1),
                ]),
                committed_input: vec![],
                spawn_entry: 0x319d0,
                spawn_accepted: vec![],
                active: vec![
                    test("image", 0x768c8, "float32", 0),
                    test("client", 0xd98, "int32", 0),
                    test("entity", 0x1ec, "int32", 0),
                ],
                continuations: vec![vec![test("client", 0xe00, "int32", 3)]],
                time_address: 0x76804,
                time_encoding: "float32",
                time_milliseconds: 1000,
                entity_client: 84,
                entity_water: Field {
                    record: "entity",
                    offset: 0x264,
                    encoding: "int32",
                },
                entity_view_height: Field {
                    record: "entity",
                    offset: 0x1fc,
                    encoding: "int32",
                },
                entity_max_health: Field {
                    record: "entity",
                    offset: 0x1e4,
                    encoding: "int32",
                },
                client_byte_length: 3832,
                client_view_angles: 0xe44,
                client_buttons: buttons,
                client_latched: latched,
                attack_entry: 0x36b60,
                attack_skips: vec![
                    Region {
                        entry: 0x36b6b,
                        join: 0x36be5,
                    },
                    Region {
                        entry: 0x36bea,
                        join: 0x36de6,
                    },
                    Region {
                        entry: 0x36d31,
                        join: 0x36dcc,
                    },
                ],
                animation_frame: Field {
                    record: "entity",
                    offset: 56,
                    encoding: "int32",
                },
                animation_end: Field {
                    record: "client",
                    offset: 0xe7c,
                    encoding: "int32",
                },
                animation_priority: Field {
                    record: "client",
                    offset: 0xe80,
                    encoding: "int32",
                },
                animation_duck: Field {
                    record: "client",
                    offset: 0xe84,
                    encoding: "int32",
                },
                animation_run: Field {
                    record: "client",
                    offset: 0xe88,
                    encoding: "int32",
                },
                delay_flag: Field {
                    record: "image",
                    offset: 0x6b694,
                    encoding: "int32",
                },
                delay_region: Region {
                    entry: 0x3676f,
                    join: 0x36793,
                },
                delay_evaluate: Evaluate::SourceFlag {
                    factors: (1.0, 0.5),
                },
                damage_address: Some(0x6b690),
                damage_encoding: Some("int32"),
                damage_factors: Some((1.0, 4.0)),
                damage_region: Some(Region {
                    entry: 0x36748,
                    join: 0x3676f,
                }),
                damage_entry: None,
                damage_result: None,
            })
        }
        XATRIX_1998_DIGEST => {
            let buttons = Field {
                record: "client",
                offset: 0xdc0,
                encoding: "int32",
            };
            let latched = Field {
                record: "client",
                offset: 0xdc8,
                encoding: "int32",
            };
            Some(WeaponProfile {
                digest,
                abi: classic_abi,
                dispatcher_rva: 0x352c0,
                decisions: decisions(&[
                    (0x35846, 0x35856, &[buttons, latched], 1),
                    (0x35c6d, 0x35c7e, &[buttons, latched], 1),
                    (0x37e2d, 0x37e3e, &[buttons, latched], 1),
                    (0x364a2, 0x364a9, &[buttons], 1),
                    (0x366d8, 0x366df, &[buttons], 1),
                    (0x36b1d, 0x36b24, &[buttons], 1),
                    (0x36b47, 0x36b4e, &[buttons], 1),
                ]),
                committed_input: vec![],
                spawn_entry: 0x30bd0,
                spawn_accepted: vec![],
                active: vec![
                    test("image", 0x740a8, "float32", 0),
                    test("entity", 0x1ec, "int32", 0),
                ],
                continuations: vec![vec![test("client", 0xdf4, "int32", 3)]],
                time_address: 0x73fe4,
                time_encoding: "float32",
                time_milliseconds: 1000,
                entity_client: 84,
                entity_water: Field {
                    record: "entity",
                    offset: 0x264,
                    encoding: "int32",
                },
                entity_view_height: Field {
                    record: "entity",
                    offset: 0x1fc,
                    encoding: "int32",
                },
                entity_max_health: Field {
                    record: "entity",
                    offset: 0x1e4,
                    encoding: "int32",
                },
                client_byte_length: 3812,
                client_view_angles: 0xe38,
                client_buttons: buttons,
                client_latched: latched,
                attack_entry: 0x35710,
                attack_skips: vec![
                    Region {
                        entry: 0x3571b,
                        join: 0x35795,
                    },
                    Region {
                        entry: 0x3579a,
                        join: 0x35996,
                    },
                    Region {
                        entry: 0x358e1,
                        join: 0x3597c,
                    },
                ],
                animation_frame: Field {
                    record: "entity",
                    offset: 56,
                    encoding: "int32",
                },
                animation_end: Field {
                    record: "client",
                    offset: 0xe70,
                    encoding: "int32",
                },
                animation_priority: Field {
                    record: "client",
                    offset: 0xe74,
                    encoding: "int32",
                },
                animation_duck: Field {
                    record: "client",
                    offset: 0xe78,
                    encoding: "int32",
                },
                animation_run: Field {
                    record: "client",
                    offset: 0xe7c,
                    encoding: "int32",
                },
                delay_flag: Field {
                    record: "image",
                    offset: 0x68e74,
                    encoding: "int32",
                },
                delay_region: Region {
                    entry: 0x3531f,
                    join: 0x35343,
                },
                delay_evaluate: Evaluate::SourceFlag {
                    factors: (1.0, 0.5),
                },
                damage_address: Some(0x68e70),
                damage_encoding: Some("int32"),
                damage_factors: Some((1.0, 4.0)),
                damage_region: Some(Region {
                    entry: 0x352f8,
                    join: 0x3531f,
                }),
                damage_entry: None,
                damage_result: None,
            })
        }
        _ => {
            let buttons = Field {
                record: "client",
                offset: 0x1860,
                encoding: "uint8",
            };
            let latched = Field {
                record: "client",
                offset: 0x1862,
                encoding: "uint8",
            };
            Some(WeaponProfile {
                digest,
                abi: retail_abi,
                dispatcher_rva: 0xf05d0,
                decisions: decisions(&[
                    (0xf0f3d, 0xf0f4d, &[buttons, latched], 1),
                    (0xf1a4b, 0xf1a5a, &[buttons, latched], 1),
                    (0xf28d1, 0xf28d8, &[buttons], 1),
                    (0xf2967, 0xf296e, &[buttons], 1),
                    (0xf2b7e, 0xf2b85, &[buttons], 1),
                    (0xf3076, 0xf307d, &[buttons], 1),
                    (0xf30be, 0xf30c5, &[buttons], 1),
                    (0x118fe0, 0x118fe7, &[buttons], 1),
                    (0x11913f, 0x119146, &[buttons], 1),
                    (0x119873, 0x11987a, &[buttons], 1),
                    (0x119cd9, 0x119ce0, &[buttons], 1),
                ]),
                committed_input: vec![vec![test("client", 0x1890, "uint8", 1)]],
                spawn_entry: 0xda4b0,
                spawn_accepted: vec![test("client", 0x1c54, "uint8", 0)],
                active: vec![
                    test("image", 0x241c30, "int64", 0),
                    test("client", 0x17d8, "uint8", 0),
                    test("client", 0x1c54, "uint8", 0),
                    test("entity", 0x7a4, "uint8", 0),
                ],
                continuations: vec![
                    vec![test("client", 0x1924, "int32", 3)],
                    vec![test("client", 0x1890, "uint8", 1)],
                ],
                time_address: 0x241b28,
                time_encoding: "int64",
                time_milliseconds: 1,
                entity_client: 0x78,
                entity_water: Field {
                    record: "entity",
                    offset: 0x83c,
                    encoding: "uint8",
                },
                entity_view_height: Field {
                    record: "entity",
                    offset: 0x7a0,
                    encoding: "int32",
                },
                entity_max_health: Field {
                    record: "entity",
                    offset: 0x77c,
                    encoding: "int32",
                },
                client_byte_length: 7344,
                client_view_angles: 0x1998,
                client_buttons: buttons,
                client_latched: latched,
                attack_entry: 0xf1180,
                attack_skips: vec![Region {
                    entry: 0xf11c3,
                    join: 0xf12d8,
                }],
                animation_frame: Field {
                    record: "entity",
                    offset: 56,
                    encoding: "int32",
                },
                animation_end: Field {
                    record: "client",
                    offset: 0x19f4,
                    encoding: "int32",
                },
                animation_priority: Field {
                    record: "client",
                    offset: 0x19f8,
                    encoding: "int32",
                },
                animation_duck: Field {
                    record: "client",
                    offset: 0x19fc,
                    encoding: "uint8",
                },
                animation_run: Field {
                    record: "client",
                    offset: 0x19fd,
                    encoding: "uint8",
                },
                delay_flag: Field {
                    record: "image",
                    offset: 0x1d634d,
                    encoding: "uint8",
                },
                delay_region: Region {
                    entry: 0xeff75,
                    join: 0xeff8a,
                },
                delay_evaluate: Evaluate::SourceAnimation {
                    entry: 0xf04f0,
                    baseline_ms: 100,
                },
                damage_address: None,
                damage_encoding: None,
                damage_factors: None,
                damage_region: None,
                damage_entry: Some(0xef5f0),
                damage_result: Some("uint8"),
            })
        }
    }
}
