// Generated from /tmp/qclink_out.json by /tmp/gen_qclink.py.
// TS oracle: /tmp/qclink_golden.ts (qcLinkBounds, scene-free).

/// One f32-exact 3-vector (components as IEEE754 bits).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VecR {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

pub struct LinkCase {
    pub name: &'static str,
    pub origin: VecR,
    pub min: VecR,
    pub max: VecR,
    pub flags: u64,
    pub expected_min: VecR,
    pub expected_max: VecR,
}

pub const LINK_CASES: &[&LinkCase] = &[
    &LinkCase {
        name: "nominal",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc1800000,
            y: 0xc1800000,
            z: 0xc1800000,
        },
        max: VecR {
            x: 0x41800000,
            y: 0x41800000,
            z: 0x41800000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0xc1880000,
            y: 0xc1880000,
            z: 0xc1880000,
        },
        expected_max: VecR {
            x: 0x41880000,
            y: 0x41880000,
            z: 0x41880000,
        },
    },
    &LinkCase {
        name: "item",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc1800000,
            y: 0xc1800000,
            z: 0xc1800000,
        },
        max: VecR {
            x: 0x41800000,
            y: 0x41800000,
            z: 0x41800000,
        },
        flags: 0x4070000000000000,
        expected_min: VecR {
            x: 0xc1f80000,
            y: 0xc1f80000,
            z: 0xc1800000,
        },
        expected_max: VecR {
            x: 0x41f80000,
            y: 0x41f80000,
            z: 0x41800000,
        },
    },
    &LinkCase {
        name: "item-trunc",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc1800000,
            y: 0xc1800000,
            z: 0xc1800000,
        },
        max: VecR {
            x: 0x41800000,
            y: 0x41800000,
            z: 0x41800000,
        },
        flags: 0x40700e6666666666,
        expected_min: VecR {
            x: 0xc1f80000,
            y: 0xc1f80000,
            z: 0xc1800000,
        },
        expected_max: VecR {
            x: 0x41f80000,
            y: 0x41f80000,
            z: 0x41800000,
        },
    },
    &LinkCase {
        name: "item-plus-bits",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc1800000,
            y: 0xc1800000,
            z: 0xc1800000,
        },
        max: VecR {
            x: 0x41800000,
            y: 0x41800000,
            z: 0x41800000,
        },
        flags: 0x407ff00000000000,
        expected_min: VecR {
            x: 0xc1f80000,
            y: 0xc1f80000,
            z: 0xc1800000,
        },
        expected_max: VecR {
            x: 0x41f80000,
            y: 0x41f80000,
            z: 0x41800000,
        },
    },
    &LinkCase {
        name: "negative-flags",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc1800000,
            y: 0xc1800000,
            z: 0xc1800000,
        },
        max: VecR {
            x: 0x41800000,
            y: 0x41800000,
            z: 0x41800000,
        },
        flags: 0xbff8000000000000,
        expected_min: VecR {
            x: 0xc1f80000,
            y: 0xc1f80000,
            z: 0xc1800000,
        },
        expected_max: VecR {
            x: 0x41f80000,
            y: 0x41f80000,
            z: 0x41800000,
        },
    },
    &LinkCase {
        name: "zero-bounds",
        origin: VecR {
            x: 0x41200000,
            y: 0x41a00000,
            z: 0x41f00000,
        },
        min: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        max: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0x41100000,
            y: 0x41980000,
            z: 0x41e80000,
        },
        expected_max: VecR {
            x: 0x41300000,
            y: 0x41a80000,
            z: 0x41f80000,
        },
    },
    &LinkCase {
        name: "asymmetric",
        origin: VecR {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        min: VecR {
            x: 0xc0a00000,
            y: 0xc1200000,
            z: 0xc1700000,
        },
        max: VecR {
            x: 0x41c80000,
            y: 0x41f00000,
            z: 0x420c0000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0xc0c00000,
            y: 0xc1300000,
            z: 0xc1800000,
        },
        expected_max: VecR {
            x: 0x41d00000,
            y: 0x41f80000,
            z: 0x42100000,
        },
    },
    &LinkCase {
        name: "fractional",
        origin: VecR {
            x: 0x3e800000,
            y: 0x3f000000,
            z: 0x3f400000,
        },
        min: VecR {
            x: 0xc1840000,
            y: 0xc1820000,
            z: 0xbe000000,
        },
        max: VecR {
            x: 0x41860000,
            y: 0x40600000,
            z: 0x41c40000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0xc18a0000,
            y: 0xc1860000,
            z: 0xbec00000,
        },
        expected_max: VecR {
            x: 0x41900000,
            y: 0x40a00000,
            z: 0x41d20000,
        },
    },
    &LinkCase {
        name: "item-fractional",
        origin: VecR {
            x: 0x3fc00000,
            y: 0x40200000,
            z: 0x40600000,
        },
        min: VecR {
            x: 0xc1840000,
            y: 0xc1820000,
            z: 0xbe000000,
        },
        max: VecR {
            x: 0x41860000,
            y: 0x40600000,
            z: 0x41c40000,
        },
        flags: 0x4070000000000000,
        expected_min: VecR {
            x: 0xc1f00000,
            y: 0xc1e60000,
            z: 0x40580000,
        },
        expected_max: VecR {
            x: 0x42050000,
            y: 0x41a80000,
            z: 0x41e00000,
        },
    },
    &LinkCase {
        name: "large",
        origin: VecR {
            x: 0x447a0000,
            y: 0xc4fa0000,
            z: 0x453b8000,
        },
        min: VecR {
            x: 0xc2c80000,
            y: 0xc3480000,
            z: 0xc3960000,
        },
        max: VecR {
            x: 0x43c80000,
            y: 0x43fa0000,
            z: 0x44160000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0x4460c000,
            y: 0xc5099000,
            z: 0x4528b000,
        },
        expected_max: VecR {
            x: 0x44af2000,
            y: 0xc4bb6000,
            z: 0x45611000,
        },
    },
    &LinkCase {
        name: "large-item",
        origin: VecR {
            x: 0x447a0000,
            y: 0xc4fa0000,
            z: 0x453b8000,
        },
        min: VecR {
            x: 0xc2c80000,
            y: 0xc3480000,
            z: 0xc3960000,
        },
        max: VecR {
            x: 0x43c80000,
            y: 0x43fa0000,
            z: 0x44160000,
        },
        flags: 0x4070000000000000,
        expected_min: VecR {
            x: 0x445d4000,
            y: 0xc50a7000,
            z: 0x4528c000,
        },
        expected_max: VecR {
            x: 0x44b0e000,
            y: 0xc4b9a000,
            z: 0x45610000,
        },
    },
    &LinkCase {
        name: "origin-negative",
        origin: VecR {
            x: 0xc2480000,
            y: 0xc2700000,
            z: 0xc28c0000,
        },
        min: VecR {
            x: 0xc1000000,
            y: 0xc1100000,
            z: 0xc1200000,
        },
        max: VecR {
            x: 0x41000000,
            y: 0x41100000,
            z: 0x41200000,
        },
        flags: 0x0000000000000000,
        expected_min: VecR {
            x: 0xc26c0000,
            y: 0xc28c0000,
            z: 0xc2a20000,
        },
        expected_max: VecR {
            x: 0xc2240000,
            y: 0xc2480000,
            z: 0xc26c0000,
        },
    },
];
