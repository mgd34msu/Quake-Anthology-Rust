// @generated from /tmp/q3topo_golden.ts via Bun; do not edit by hand.
// Oracle expectations for Q3 collision topology (topology.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3TopoObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q3TopoCase {
    pub name: &'static str,
    pub obs: &'static [Q3TopoObs],
}

pub const Q3TOPO_CASES: &[&Q3TopoCase] = &[&Q3TopoCase {
    name: "q3topo",
    obs: &[
        Q3TopoObs {
            key: "point-leaf-pos",
            value: "0",
        },
        Q3TopoObs {
            key: "point-leaf-neg",
            value: "1",
        },
        Q3TopoObs {
            key: "box-leaves",
            value: "0,1|top=0|last=1|ov=false",
        },
        Q3TopoObs {
            key: "box-brushes",
            value: "1:1",
        },
        Q3TopoObs {
            key: "box-brushes-out",
            value: "0",
        },
        Q3TopoObs {
            key: "leaf-area",
            value: "2",
        },
        Q3TopoObs {
            key: "leaf-cluster",
            value: "1",
        },
        Q3TopoObs {
            key: "cluster-visible-0-1",
            value: "true",
        },
        Q3TopoObs {
            key: "cluster-visible-0-0",
            value: "false",
        },
        Q3TopoObs {
            key: "areas-connected",
            value: "false",
        },
        Q3TopoObs {
            key: "area-bits",
            value: "2",
        },
    ],
}];
