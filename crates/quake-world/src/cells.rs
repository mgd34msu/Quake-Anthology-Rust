// SPDX-License-Identifier: GPL-2.0-or-later
//! Convex BSP leaf-cell geometry (`world/geometry/q1-solid/polyhedron.ts`).
//! Cells are derived collision geometry; native clipnodes stay a separate
//! source authority. Vector math is f64 (donor precision): the TS pipeline
//! is unrounded, so f32 storage would drift past the 1e-7 tolerances.

use quake_contracts::math::{Bounds, Plane, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl From<Vec3> for FVec3 {
    fn from(v: Vec3) -> Self {
        Self {
            x: v.x as f64,
            y: v.y as f64,
            z: v.z as f64,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FPlane {
    pub normal: FVec3,
    pub distance: f64,
}

impl From<Plane> for FPlane {
    fn from(p: Plane) -> Self {
        Self {
            normal: p.normal.into(),
            distance: p.distance as f64,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellFace {
    pub plane: FPlane,
    pub vertices: Vec<FVec3>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConvexCell {
    pub faces: Vec<CellFace>,
}

pub fn dot(a: FVec3, b: FVec3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

pub fn add(a: FVec3, b: FVec3) -> FVec3 {
    FVec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

pub fn sub(a: FVec3, b: FVec3) -> FVec3 {
    FVec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

pub fn scale(a: FVec3, s: f64) -> FVec3 {
    FVec3 {
        x: a.x * s,
        y: a.y * s,
        z: a.z * s,
    }
}

pub fn cross(a: FVec3, b: FVec3) -> FVec3 {
    FVec3 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

pub fn length(a: FVec3) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: FVec3) -> FVec3 {
    scale(a, 1.0 / length(a))
}

pub fn negate_plane(p: FPlane) -> FPlane {
    FPlane {
        normal: scale(p.normal, -1.0),
        distance: -p.distance,
    }
}

pub fn lerp(a: FVec3, b: FVec3, t: f64) -> FVec3 {
    add(a, scale(sub(b, a), t))
}

pub const AXES: [FVec3; 3] = [
    FVec3 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    },
    FVec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    },
    FVec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    },
];

pub fn box_cell(bounds: &Bounds) -> ConvexCell {
    box_cell_bounds((bounds.min.into(), bounds.max.into()))
}

pub fn box_cell_bounds(bounds: (FVec3, FVec3)) -> ConvexCell {
    let a = bounds.0;
    let b = bounds.1;
    let p000 = FVec3 {
        x: a.x,
        y: a.y,
        z: a.z,
    };
    let p001 = FVec3 {
        x: a.x,
        y: a.y,
        z: b.z,
    };
    let p010 = FVec3 {
        x: a.x,
        y: b.y,
        z: a.z,
    };
    let p011 = FVec3 {
        x: a.x,
        y: b.y,
        z: b.z,
    };
    let p100 = FVec3 {
        x: b.x,
        y: a.y,
        z: a.z,
    };
    let p101 = FVec3 {
        x: b.x,
        y: a.y,
        z: b.z,
    };
    let p110 = FVec3 {
        x: b.x,
        y: b.y,
        z: a.z,
    };
    let p111 = FVec3 {
        x: b.x,
        y: b.y,
        z: b.z,
    };
    ConvexCell {
        faces: vec![
            CellFace {
                plane: FPlane {
                    normal: AXES[0],
                    distance: b.x,
                },
                vertices: vec![p100, p110, p111, p101],
            },
            CellFace {
                plane: FPlane {
                    normal: scale(AXES[0], -1.0),
                    distance: -a.x,
                },
                vertices: vec![p000, p001, p011, p010],
            },
            CellFace {
                plane: FPlane {
                    normal: AXES[1],
                    distance: b.y,
                },
                vertices: vec![p010, p011, p111, p110],
            },
            CellFace {
                plane: FPlane {
                    normal: scale(AXES[1], -1.0),
                    distance: -a.y,
                },
                vertices: vec![p000, p100, p101, p001],
            },
            CellFace {
                plane: FPlane {
                    normal: AXES[2],
                    distance: b.z,
                },
                vertices: vec![p001, p101, p111, p011],
            },
            CellFace {
                plane: FPlane {
                    normal: scale(AXES[2], -1.0),
                    distance: -a.z,
                },
                vertices: vec![p000, p010, p110, p100],
            },
        ],
    }
}

fn cell_bounds(cell: &ConvexCell) -> Option<[f64; 6]> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for face in &cell.faces {
        for point in &face.vertices {
            if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
                return None;
            }
            min_x = min_x.min(point.x);
            min_y = min_y.min(point.y);
            min_z = min_z.min(point.z);
            max_x = max_x.max(point.x);
            max_y = max_y.max(point.y);
            max_z = max_z.max(point.z);
        }
    }
    if min_x == f64::INFINITY {
        None
    } else {
        Some([min_x, min_y, min_z, max_x, max_y, max_z])
    }
}

fn cap_contains_point(cap: &[FVec3], point: FVec3) -> bool {
    cap.iter().any(|vertex| length(sub(*vertex, point)) < 1e-7)
}

fn close_cell(mut faces: Vec<CellFace>, cap: &[FVec3], plane: FPlane) -> Option<ConvexCell> {
    if cap.len() >= 3 {
        let sum = cap
            .iter()
            .fold(FVec3::default(), |acc, point| add(acc, *point));
        let center = scale(sum, 1.0 / cap.len() as f64);
        let axis = if plane.normal.z.abs() < 0.9 {
            AXES[2]
        } else {
            AXES[1]
        };
        let u = unit(cross(axis, plane.normal));
        let v = cross(plane.normal, u);
        let mut angled: Vec<(FVec3, f64)> = cap
            .iter()
            .map(|point| {
                (
                    *point,
                    dot(sub(*point, center), v).atan2(dot(sub(*point, center), u)),
                )
            })
            .collect();
        angled.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        faces.push(CellFace {
            plane,
            vertices: angled.into_iter().map(|(point, _)| point).collect(),
        });
    }
    if faces.len() >= 4 {
        Some(ConvexCell { faces })
    } else {
        None
    }
}

/// Keep n.p <= d. The query envelope bounds otherwise unbounded BSP cells.
pub fn clip_cell(cell: &ConvexCell, plane: FPlane) -> Option<ConvexCell> {
    let mut outside = false;
    let mut inside = false;
    'classify: for face in &cell.faces {
        for point in &face.vertices {
            let d = dot(*point, plane.normal) - plane.distance;
            if d > 1e-8 {
                outside = true;
            }
            if d < -1e-8 {
                inside = true;
            }
            if outside && inside {
                break 'classify;
            }
        }
    }
    if !outside {
        return Some(cell.clone());
    }
    if !inside {
        return None;
    }
    let mut faces = Vec::new();
    let mut cap: Vec<FVec3> = Vec::new();
    for face in &cell.faces {
        let mut vertices = Vec::new();
        let count = face.vertices.len();
        for i in 0..count {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % count];
            let da = dot(a, plane.normal) - plane.distance;
            let db = dot(b, plane.normal) - plane.distance;
            if da <= 0.0 {
                vertices.push(a);
            }
            if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
                let point = lerp(a, b, da / (da - db));
                vertices.push(point);
                if !cap_contains_point(&cap, point) {
                    cap.push(point);
                }
            } else if da == 0.0 && !cap_contains_point(&cap, a) {
                cap.push(a);
            }
        }
        if vertices.len() >= 3 {
            faces.push(CellFace {
                plane: face.plane,
                vertices,
            });
        }
    }
    close_cell(faces, &cap, plane)
}

/// Both BSP children share each edge intersection and its cap insertion order.
pub fn split_cell(cell: &ConvexCell, plane: FPlane) -> (Option<ConvexCell>, Option<ConvexCell>) {
    let n = plane.normal;
    if n.x.is_finite() && n.y.is_finite() && n.z.is_finite() && plane.distance.is_finite() {
        if let Some(bounds) = cell_bounds(cell) {
            let lower = (if n.x < 0.0 { bounds[3] } else { bounds[0] }) * n.x
                + (if n.y < 0.0 { bounds[4] } else { bounds[1] }) * n.y
                + (if n.z < 0.0 { bounds[5] } else { bounds[2] }) * n.z
                - plane.distance;
            let upper = (if n.x < 0.0 { bounds[0] } else { bounds[3] }) * n.x
                + (if n.y < 0.0 { bounds[1] } else { bounds[4] }) * n.y
                + (if n.z < 0.0 { bounds[2] } else { bounds[5] }) * n.z
                - plane.distance;
            if lower.is_finite() && upper.is_finite() {
                if upper < -1e-8 {
                    return (None, Some(cell.clone()));
                }
                if lower > 1e-8 {
                    return (Some(cell.clone()), None);
                }
                if lower >= -1e-8 && upper <= 1e-8 {
                    return (Some(cell.clone()), Some(cell.clone()));
                }
            }
        }
    }
    let mut outside = false;
    let mut inside = false;
    'classify: for face in &cell.faces {
        for point in &face.vertices {
            let distance = dot(*point, plane.normal) - plane.distance;
            if !distance.is_finite() {
                return (clip_cell(cell, negate_plane(plane)), clip_cell(cell, plane));
            }
            if distance > 1e-8 {
                outside = true;
            }
            if distance < -1e-8 {
                inside = true;
            }
            if outside && inside {
                break 'classify;
            }
        }
    }
    if !outside || !inside {
        return (
            if inside { None } else { Some(cell.clone()) },
            if outside { None } else { Some(cell.clone()) },
        );
    }
    let opposite = negate_plane(plane);
    let mut front: Vec<CellFace> = Vec::new();
    let mut back: Vec<CellFace> = Vec::new();
    let mut cap: Vec<FVec3> = Vec::new();
    for face in &cell.faces {
        let mut front_vertices = Vec::new();
        let mut back_vertices = Vec::new();
        let count = face.vertices.len();
        for i in 0..count {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % count];
            let da = dot(a, plane.normal) - plane.distance;
            let db = dot(b, plane.normal) - plane.distance;
            if !da.is_finite() || !db.is_finite() {
                return (clip_cell(cell, opposite), clip_cell(cell, plane));
            }
            if da >= 0.0 {
                front_vertices.push(a);
            }
            if da <= 0.0 {
                back_vertices.push(a);
            }
            if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
                let point = lerp(a, b, da / (da - db));
                front_vertices.push(point);
                back_vertices.push(point);
                if !cap_contains_point(&cap, point) {
                    cap.push(point);
                }
            } else if da == 0.0 && !cap_contains_point(&cap, a) {
                cap.push(a);
            }
        }
        if front_vertices.len() >= 3 {
            front.push(CellFace {
                plane: face.plane,
                vertices: front_vertices,
            });
        }
        if back_vertices.len() >= 3 {
            back.push(CellFace {
                plane: face.plane,
                vertices: back_vertices,
            });
        }
    }
    (
        close_cell(front, &cap, opposite),
        close_cell(back, &cap, plane),
    )
}

pub fn cell_vertices(cell: &ConvexCell) -> Vec<FVec3> {
    cell.faces
        .iter()
        .flat_map(|face| face.vertices.iter().copied())
        .collect()
}

/// Full separating axes include edge cross products, not only BSP face planes.
pub fn box_separating_planes(cell: &ConvexCell, axes: &[FVec3]) -> Vec<FPlane> {
    let mut normals: Vec<FVec3> = Vec::new();
    let mut axial_seen = 0u32;
    let insert = |normal: FVec3, normals: &mut Vec<FVec3>, seen: &mut u32| {
        let magnitude = length(normal);
        if magnitude < 1e-8 {
            return;
        }
        let n = scale(normal, 1.0 / magnitude);
        let axial = if n.y == 0.0 && n.z == 0.0 {
            if n.x == 1.0 {
                1
            } else if n.x == -1.0 {
                2
            } else {
                0
            }
        } else if n.x == 0.0 && n.z == 0.0 {
            if n.y == 1.0 {
                4
            } else if n.y == -1.0 {
                8
            } else {
                0
            }
        } else if n.x == 0.0 && n.y == 0.0 {
            if n.z == 1.0 {
                16
            } else if n.z == -1.0 {
                32
            } else {
                0
            }
        } else {
            0
        };
        if (*seen & axial) != 0 {
            return;
        }
        if !normals.iter().any(|p| dot(*p, n) > 1.0 - 1e-10) {
            normals.push(n);
        }
        *seen |= axial;
    };
    for face in &cell.faces {
        insert(face.plane.normal, &mut normals, &mut axial_seen);
        let count = face.vertices.len();
        for i in 0..count {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % count];
            let edge = sub(b, a);
            for axis in axes {
                let n = cross(edge, *axis);
                insert(n, &mut normals, &mut axial_seen);
                insert(scale(n, -1.0), &mut normals, &mut axial_seen);
            }
        }
    }
    for axis in axes {
        insert(*axis, &mut normals, &mut axial_seen);
        insert(scale(*axis, -1.0), &mut normals, &mut axial_seen);
    }
    let vertices = cell_vertices(cell);
    normals
        .into_iter()
        .map(|normal| FPlane {
            distance: vertices
                .iter()
                .map(|p| dot(normal, *p))
                .fold(f64::NEG_INFINITY, f64::max),
            normal,
        })
        .collect()
}
