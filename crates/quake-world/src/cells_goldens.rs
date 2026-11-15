// Generated from /tmp/cells_out.json by /tmp/gen_cells.py.
// TS oracle: /tmp/cells_golden.ts (world/geometry/q1-solid/polyhedron.ts, clipspace.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct CellsCase {
    pub name: &'static str,
    pub obs: &'static [CellsObs],
}

pub const CELLS_CASES: &[&CellsCase] = &[
    &CellsCase { name: "box", obs: &[CellsObs { key: "box-faces", value: "6" }, CellsObs { key: "box-verts", value: "24" }, CellsObs { key: "box-first-face", value: "faces=6|p(1,0,0;16)[n=4]{16,0,0" }] },
    &CellsCase { name: "split", obs: &[CellsObs { key: "split-center-front", value: "faces=6|p(1,0,0;16)[n=4]{16,0,0 16,16,0 16,16,16 16,0,16} p(0,1,0;16)[n=4]{8,16,16 16,16,16 16,16,0 8,16,0} p(0,-1,0;0)[n=4]{8,0,0 16,0,0 16,0,16 8,0,16} p(0,0,1;16)[n=4]{8,0,16 16,0,16 16,16,16 8,16,16} p(0,0,-1;0)[n=4]{8,16,0 16,16,0 16,0,0 8,0,0} p(-1,0,0;-8)[n=4]{8,16,0 8,0,0 8,0,16 8,16,16}" }, CellsObs { key: "split-center-back", value: "faces=6|p(-1,0,0;0)[n=4]{0,0,0 0,0,16 0,16,16 0,16,0} p(0,1,0;16)[n=4]{0,16,0 0,16,16 8,16,16 8,16,0} p(0,-1,0;0)[n=4]{0,0,0 8,0,0 8,0,16 0,0,16} p(0,0,1;16)[n=4]{0,0,16 8,0,16 8,16,16 0,16,16} p(0,0,-1;0)[n=4]{0,0,0 0,16,0 8,16,0 8,0,0} p(1,0,0;8)[n=4]{8,0,0 8,16,0 8,16,16 8,0,16}" }, CellsObs { key: "split-tilt-front", value: "faces=7|p(1,0,0;16)[n=4]{16,0,0 16,16,0 16,16,16 16,0,16} p(-1,0,0;0)[n=4]{0,12,16 0,16,16 0,16,0 0,12,0} p(0,1,0;16)[n=4]{0,16,0 0,16,16 16,16,16 16,16,0} p(0,-1,0;0)[n=4]{12,0,0 16,0,0 16,0,16 12,0,16} p(0,0,1;16)[n=5]{12,0,16 16,0,16 16,16,16 0,16,16 0,12,16} p(0,0,-1;0)[n=5]{0,12,0 0,16,0 16,16,0 16,0,0 12,0,0} p(-0.7071067811865475,-0.7071067811865475,0;-8.48528137423857)[n=4]{0,12,0 12,0,0 12,0,16 0,12,16}" }, CellsObs { key: "split-tilt-back", value: "faces=5|p(-1,0,0;0)[n=4]{0,0,0 0,0,16 0,12,16 0,12,0} p(0,-1,0;0)[n=4]{0,0,0 12,0,0 12,0,16 0,0,16} p(0,0,1;16)[n=3]{0,0,16 12,0,16 0,12,16} p(0,0,-1;0)[n=3]{0,0,0 0,12,0 12,0,0} p(0.7071067811865475,0.7071067811865475,0;8.48528137423857)[n=4]{12,0,0 0,12,0 0,12,16 12,0,16}" }] },
    &CellsCase { name: "clip", obs: &[CellsObs { key: "clip-corner", value: "faces=6|p(1,0,0;16)[n=4]{16,0,0 16,16,0 16,16,16 16,0,16} p(0,1,0;16)[n=4]{4,16,16 16,16,16 16,16,0 4,16,0} p(0,-1,0;0)[n=4]{4,0,0 16,0,0 16,0,16 4,0,16} p(0,0,1;16)[n=4]{4,0,16 16,0,16 16,16,16 4,16,16} p(0,0,-1;0)[n=4]{4,16,0 16,16,0 16,0,0 4,0,0} p(-1,0,0;-4)[n=4]{4,16,0 4,0,0 4,0,16 4,16,16}" }, CellsObs { key: "clip-keep", value: "faces=6|p(1,0,0;16)[n=4]{16,0,0 16,16,0 16,16,16 16,0,16} p(-1,0,0;0)[n=4]{0,0,0 0,0,16 0,16,16 0,16,0} p(0,1,0;16)[n=4]{0,16,0 0,16,16 16,16,16 16,16,0} p(0,-1,0;0)[n=4]{0,0,0 16,0,0 16,0,16 0,0,16} p(0,0,1;16)[n=4]{0,0,16 16,0,16 16,16,16 0,16,16} p(0,0,-1;0)[n=4]{0,0,0 0,16,0 16,16,0 16,0,0}" }, CellsObs { key: "clip-drop", value: "null" }] },
    &CellsCase { name: "sep", obs: &[CellsObs { key: "sep-count", value: "6" }, CellsObs { key: "sep-dists", value: "16,0,16,0,16,0" }] },
    &CellsCase { name: "derived", obs: &[CellsObs { key: "derived-count", value: "0" }, CellsObs { key: "derived-cells", value: "" }, CellsObs { key: "derived-empty", value: "0" }, CellsObs { key: "derived-cycle", value: "Cycle in Quake clip-space BSP" }] },
];
