// @generated from /tmp/q3poly_golden.ts via Bun; do not edit by hand.
#![allow(clippy::type_complexity)]
// Oracle expectations for polylib.ts + patch.ts.

pub const WINDING_AREA: f32 = f32::from_bits(0x42c80000);
pub const WINDING_CENTER: (f32, f32, f32) = (
    f32::from_bits(0x40a00000),
    f32::from_bits(0x40a00000),
    f32::from_bits(0x00000000),
);
pub const WINDING_REVERSE_FIRST: (f32, f32, f32) = (
    f32::from_bits(0x00000000),
    f32::from_bits(0x41200000),
    f32::from_bits(0x00000000),
);
pub const WINDING_BOUNDS_MIN: (f32, f32, f32) = (
    f32::from_bits(0x00000000),
    f32::from_bits(0x00000000),
    f32::from_bits(0x00000000),
);
pub const WINDING_BOUNDS_MAX: (f32, f32, f32) = (
    f32::from_bits(0x41200000),
    f32::from_bits(0x41200000),
    f32::from_bits(0x00000000),
);
pub const WINDING_AREA_BITS: u32 = 0x42c80000;

pub const COLINEAR_POINTS: &[(f32, f32, f32)] = &[
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x41a00000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
];
pub const COLINEAR_REMOVED: i32 = 2;

pub const CLIP_FRONT: Option<&[(f32, f32, f32)]> = Some(&[
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
]);
pub const CLIP_BACK: Option<&[(f32, f32, f32)]> = Some(&[
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
]);
pub const CLIP_SIDE: u8 = 3;
pub const CHOP_FRONT: Option<&[(f32, f32, f32)]> = Some(&[
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x41200000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x40a00000),
        f32::from_bits(0x41200000),
        f32::from_bits(0x00000000),
    ),
]);

pub const BASE_POINTS: &[(f32, f32, f32)] = &[
    (
        f32::from_bits(0x477fff00),
        f32::from_bits(0x477fff00),
        f32::from_bits(0x40400000),
    ),
    (
        f32::from_bits(0x477fff00),
        f32::from_bits(0xc77fff00),
        f32::from_bits(0x40400000),
    ),
    (
        f32::from_bits(0xc77fff00),
        f32::from_bits(0xc77fff00),
        f32::from_bits(0x40400000),
    ),
    (
        f32::from_bits(0xc77fff00),
        f32::from_bits(0x477fff00),
        f32::from_bits(0x40400000),
    ),
];
pub const BASE_BOUNDS_MIN: (f32, f32, f32) = (
    f32::from_bits(0xc77fff00),
    f32::from_bits(0xc77fff00),
    f32::from_bits(0x40400000),
);
pub const BASE_BOUNDS_MAX: (f32, f32, f32) = (
    f32::from_bits(0x477fff00),
    f32::from_bits(0x477fff00),
    f32::from_bits(0x40400000),
);
pub const COUNTER_ALLOCS: i32 = 9;
pub const COUNTER_POINTS: i32 = 54;
pub const COUNTER_ACTIVE: i32 = 0;

pub const FLAT_PLANES: &[(f32, f32, f32, f32)] = &[
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x41200000),
    ),
    (
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x41a00000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x41a00000),
    ),
    (
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xc1a00000),
    ),
    (
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x42200000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xc1a00000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x42200000),
    ),
];
pub const FLAT_FACETS: &[(usize, &[(usize, bool, bool)])] = &[
    (
        0,
        &[
            (1, false, false),
            (4, false, true),
            (2, false, true),
            (3, false, false),
            (0, true, false),
        ],
    ),
    (
        0,
        &[
            (5, false, true),
            (4, false, true),
            (6, false, false),
            (3, false, false),
            (0, true, false),
        ],
    ),
    (
        0,
        &[
            (1, false, false),
            (8, false, false),
            (2, false, true),
            (7, false, true),
            (0, true, false),
        ],
    ),
    (
        0,
        &[
            (5, false, true),
            (8, false, false),
            (6, false, false),
            (7, false, true),
            (0, true, false),
        ],
    ),
];
pub const FLAT_BOUNDS_MIN: (f32, f32, f32) = (
    f32::from_bits(0xbf800000),
    f32::from_bits(0xbf800000),
    f32::from_bits(0x41100000),
);
pub const FLAT_BOUNDS_MAX: (f32, f32, f32) = (
    f32::from_bits(0x42240000),
    f32::from_bits(0x42240000),
    f32::from_bits(0x41300000),
);

pub const CURVED_PLANES: &[(f32, f32, f32, f32)] = &[
    (
        f32::from_bits(0xbe82ee67),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f777ce6),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0xbea2f327),
        f32::from_bits(0x3d8b8efc),
        f32::from_bits(0x3f720f9c),
        f32::from_bits(0x34f55fb4),
    ),
    (
        f32::from_bits(0xbcae2cda),
        f32::from_bits(0x3d932e0d),
        f32::from_bits(0x3f7f47b2),
        f32::from_bits(0x40c9340d),
    ),
    (
        f32::from_bits(0xbcdd8075),
        f32::from_bits(0x3d9ef3c4),
        f32::from_bits(0x3f7f2247),
        f32::from_bits(0x40c56208),
    ),
    (
        f32::from_bits(0xbda1a6af),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f7f3388),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0xbe80e0f6),
        f32::from_bits(0x3e349a87),
        f32::from_bits(0x3f739bb4),
        f32::from_bits(0x4061c128),
    ),
    (
        f32::from_bits(0xbbcd9fa6),
        f32::from_bits(0x3e3a9bd1),
        f32::from_bits(0x3f7bb54a),
        f32::from_bits(0x410b88de),
    ),
    (
        f32::from_bits(0xbcab3a51),
        f32::from_bits(0x3e490d0d),
        f32::from_bits(0x3f7af5d0),
        f32::from_bits(0x410b1eb8),
    ),
    (
        f32::from_bits(0xbf777ce6),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbe82ee67),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0xbcb2140c),
        f32::from_bits(0xbf7f67aa),
        f32::from_bits(0x3d844463),
        f32::from_bits(0x3331cd6c),
    ),
    (
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x419fff2f),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xb6cc8080),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x419fff2e),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x40a94a2e),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbe82ee69),
        f32::from_bits(0x3f777ce5),
        f32::from_bits(0xb5ac4e26),
    ),
    (
        f32::from_bits(0x3f3504f1),
        f32::from_bits(0xbf3504f6),
        f32::from_bits(0x00000000),
        f32::from_bits(0xb69abdbd),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x40d76b4d),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3d933690),
        f32::from_bits(0x3f7f5678),
        f32::from_bits(0x40d6dd4e),
    ),
    (
        f32::from_bits(0xbea35458),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f729ffd),
        f32::from_bits(0x38accfcc),
    ),
    (
        f32::from_bits(0x3f7fe80a),
        f32::from_bits(0x3b0994cb),
        f32::from_bits(0x3cdcd4d5),
        f32::from_bits(0x4220b9d3),
    ),
    (
        f32::from_bits(0xbb09f2b9),
        f32::from_bits(0xbf7f3a50),
        f32::from_bits(0x3d9ee4cc),
        f32::from_bits(0x3ef5dac3),
    ),
    (
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x421fee5f),
    ),
    (
        f32::from_bits(0x3caea06c),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf7ff11c),
        f32::from_bits(0xc09b9aca),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3d4f96e3),
        f32::from_bits(0x3f7fabc7),
        f32::from_bits(0x40d71f92),
    ),
    (
        f32::from_bits(0x3d4f96be),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f7fabc8),
        f32::from_bits(0x40f78745),
    ),
    (
        f32::from_bits(0x3f3504e3),
        f32::from_bits(0xbf350503),
        f32::from_bits(0x00000000),
        f32::from_bits(0x41620f4e),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0xc0b6f8ae),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x40e8c5c6),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3d9f02a6),
        f32::from_bits(0x3f7f3a2b),
        f32::from_bits(0x40e812f8),
    ),
    (
        f32::from_bits(0xbcde2c02),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f7fe7e5),
        f32::from_bits(0x40c5f935),
    ),
    (
        f32::from_bits(0xbf3504e7),
        f32::from_bits(0x3f350500),
        f32::from_bits(0x00000000),
        f32::from_bits(0xc1626cad),
    ),
    (
        f32::from_bits(0xbf7f3388),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbda1a6af),
        f32::from_bits(0x00000000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x42200000),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x3fcab23d),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbda1a6ac),
        f32::from_bits(0x3f7f3388),
        f32::from_bits(0xbfca1056),
    ),
    (
        f32::from_bits(0x3f3504f5),
        f32::from_bits(0xbf3504f2),
        f32::from_bits(0x00000000),
        f32::from_bits(0xc162462c),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3e3a9cc0),
        f32::from_bits(0x3f7bb68e),
        f32::from_bits(0x410d8b9e),
    ),
    (
        f32::from_bits(0x3a987090),
        f32::from_bits(0x3f7bb69a),
        f32::from_bits(0xbe3a9ac7),
        f32::from_bits(0x421c4272),
    ),
    (
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x4220445c),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xc19f8037),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3e3463aa),
        f32::from_bits(0x3f7bff1a),
        f32::from_bits(0x410bb74f),
    ),
    (
        f32::from_bits(0x3e3463a7),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f7bff1a),
        f32::from_bits(0x410be5af),
    ),
    (
        f32::from_bits(0x3f3504f2),
        f32::from_bits(0xbf3504f5),
        f32::from_bits(0x00000000),
        f32::from_bits(0x3d3a2652),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3f800000),
        f32::from_bits(0x00000000),
        f32::from_bits(0x42205319),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x00000000),
        f32::from_bits(0xbf800000),
        f32::from_bits(0xbfd929ea),
    ),
    (
        f32::from_bits(0x00000000),
        f32::from_bits(0x3e4906e9),
        f32::from_bits(0x3f7b04b9),
        f32::from_bits(0x41188396),
    ),
    (
        f32::from_bits(0x3f7fffa5),
        f32::from_bits(0xbb5833f5),
        f32::from_bits(0x00000000),
        f32::from_bits(0x421fbc6a),
    ),
];
pub const CURVED_FACETS: &[(usize, &[(usize, bool, bool)])] = &[
    (
        0,
        &[
            (8, false, false),
            (5, false, false),
            (1, true, false),
            (10, false, false),
            (11, false, false),
            (12, false, false),
            (13, false, false),
            (14, false, false),
            (15, false, false),
            (16, false, false),
            (17, false, false),
            (0, true, false),
        ],
    ),
    (
        1,
        &[
            (2, false, false),
            (9, false, false),
            (0, true, false),
            (10, false, false),
            (11, false, false),
            (12, false, false),
            (13, false, false),
            (14, false, false),
            (18, false, false),
            (19, false, false),
            (20, false, false),
            (16, true, false),
            (17, true, false),
            (1, true, false),
        ],
    ),
    (
        2,
        &[
            (1, false, false),
            (7, false, false),
            (3, true, false),
            (11, true, false),
            (23, false, false),
            (12, false, false),
            (13, false, false),
            (15, true, false),
            (18, false, false),
            (19, true, false),
            (24, false, false),
            (25, false, false),
            (26, false, false),
            (27, false, false),
            (2, true, false),
        ],
    ),
    (
        3,
        &[
            (21, false, false),
            (22, false, false),
            (2, true, false),
            (11, true, false),
            (23, false, false),
            (12, false, false),
            (13, false, false),
            (28, false, false),
            (29, false, false),
            (30, false, false),
            (31, false, false),
            (25, true, false),
            (26, true, false),
            (32, false, false),
            (3, true, false),
        ],
    ),
    (
        4,
        &[
            (33, false, false),
            (34, false, false),
            (5, true, false),
            (10, false, false),
            (11, false, false),
            (13, true, false),
            (14, false, false),
            (35, false, false),
            (36, false, false),
            (37, false, false),
            (4, true, false),
        ],
    ),
    (
        5,
        &[
            (6, false, false),
            (0, false, false),
            (4, true, false),
            (10, false, false),
            (11, false, false),
            (13, true, false),
            (34, false, false),
            (14, false, false),
            (15, false, false),
            (38, false, false),
            (36, true, false),
            (37, true, false),
            (5, true, false),
        ],
    ),
    (
        6,
        &[
            (5, false, false),
            (39, false, false),
            (7, true, false),
            (11, true, false),
            (40, false, false),
            (41, false, false),
            (34, false, false),
            (35, true, false),
            (15, false, false),
            (38, true, false),
            (42, false, false),
            (43, false, false),
            (44, false, false),
            (6, true, false),
        ],
    ),
    (
        7,
        &[
            (21, false, false),
            (2, false, false),
            (6, true, false),
            (11, true, false),
            (40, false, false),
            (13, true, false),
            (45, false, false),
            (46, false, false),
            (28, true, false),
            (47, false, false),
            (48, false, false),
            (24, true, false),
            (42, true, false),
            (43, true, false),
            (17, true, false),
            (7, true, false),
        ],
    ),
];
pub const CURVED_BOUNDS_MIN: (f32, f32, f32) = (
    f32::from_bits(0xbf800000),
    f32::from_bits(0xbf800000),
    f32::from_bits(0xbf800000),
);
pub const CURVED_BOUNDS_MAX: (f32, f32, f32) = (
    f32::from_bits(0x42240000),
    f32::from_bits(0x42240000),
    f32::from_bits(0x410463dc),
);

pub const FLAT_POS: bool = false;
pub const FLAT_POS_OUT: bool = false;
pub const FLAT_FRACTION: f32 = f32::from_bits(0x3f66147b);
pub const FLAT_TRACE_PLANE: (f32, f32, f32, f32) = (
    f32::from_bits(0x00000000),
    f32::from_bits(0x00000000),
    f32::from_bits(0x3f800000),
    f32::from_bits(0x41200000),
);
pub const CURVED_POS: bool = true;
pub const CURVED_TRACE_IS_NONE: bool = true;
