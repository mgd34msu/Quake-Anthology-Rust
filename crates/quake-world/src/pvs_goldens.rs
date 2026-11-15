// @generated from /tmp/pvs_golden.ts via Bun; do not edit by hand.
// Oracle expectations for Q1 PVS/PHS visibility and cluster visibility.

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PvsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct PvsCase {
    pub name: &'static str,
    pub obs: &'static [PvsObs],
}

pub const PVS_CASES: &[&PvsCase] = &[&PvsCase {
    name: "pvs",
    obs: &[
        PvsObs {
            key: "row-leaf0",
            value: "ff,ff",
        },
        PvsObs {
            key: "row-leaf1",
            value: "ab,00",
        },
        PvsObs {
            key: "row-leaf2",
            value: "00,00",
        },
        PvsObs {
            key: "row-leaf3",
            value: "ff,ff",
        },
        PvsObs {
            key: "row-leaf4",
            value: "ff,ff",
        },
        PvsObs {
            key: "row-leaf5-null-offset",
            value: "ff,ff",
        },
        PvsObs {
            key: "row-empty-data",
            value: "ff,ff",
        },
        PvsObs {
            key: "row-zero-leaves",
            value: "",
        },
        PvsObs {
            key: "cv-pvs-0-0",
            value: "true",
        },
        PvsObs {
            key: "cv-pvs-0-1",
            value: "true",
        },
        PvsObs {
            key: "cv-pvs-0-7",
            value: "true",
        },
        PvsObs {
            key: "cv-pvs-0-8",
            value: "false",
        },
        PvsObs {
            key: "cv-pvs-1-0",
            value: "false",
        },
        PvsObs {
            key: "cv-pvs-3-8",
            value: "true",
        },
        PvsObs {
            key: "cv-from-negative",
            value: "true",
        },
        PvsObs {
            key: "cv-to-negative",
            value: "false",
        },
        PvsObs {
            key: "cv-phs-0-0",
            value: "true",
        },
        PvsObs {
            key: "cv-phs-0-2",
            value: "true",
        },
        PvsObs {
            key: "cv-phs-1-1",
            value: "false",
        },
    ],
}];
