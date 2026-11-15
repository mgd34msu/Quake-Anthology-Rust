// SPDX-License-Identifier: GPL-2.0-or-later
//! Contents conversion and BSP leaf.
//! Port of `src/world/collision/contents.ts` + `src/world/collision/q2.ts`
//! (point-contents subset).

use quake_contracts::math::{Plane, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionFamily {
    Q1,
    Q2,
    Q3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TracePolicy {
    Q1,
    Q2 { contents_mask: i32 },
    Q3 { contents_mask: i32 },
}

/// Source flags stay in their geometry; only the selected gameplay
/// boundary maps them.
pub fn convert_contents(contents: i32, from: CollisionFamily, to: CollisionFamily) -> i32 {
    if from == to {
        return contents;
    }
    if from == CollisionFamily::Q1 {
        return match contents {
            -2 => 1,
            -3 => 32,
            -4 => 16,
            -5 => 8,
            -6 => 1,
            -9 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x40000
                } else {
                    0
                })
            }
            -10 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x80000
                } else {
                    0
                })
            }
            -11 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x100000
                } else {
                    0
                })
            }
            -12 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x200000
                } else {
                    0
                })
            }
            -13 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x400000
                } else {
                    0
                })
            }
            -14 => {
                32 | (if to == CollisionFamily::Q2 {
                    0x800000
                } else {
                    0
                })
            }
            _ => 0,
        };
    }
    if to == CollisionFamily::Q1 {
        if (contents
            & (if from == CollisionFamily::Q2 {
                0xe201_0003u32 as i32
            } else {
                0x0201_0001u32 as i32
            }))
            != 0
        {
            return -2;
        }
        if (contents & 8) != 0 {
            return -5;
        }
        if (contents & 16) != 0 {
            return -4;
        }
        if (contents & 32) != 0 {
            return -3;
        }
        return -1;
    }
    let mut result = contents & 0x0f03_8079u32 as i32;
    if from == CollisionFamily::Q2 {
        if (contents & 2) != 0 {
            result |= 1;
        }
        if (contents & 0xc000_0000u32 as i32) != 0 {
            result |= 0x0200_0000;
        }
        if (contents & 0x1000_0000u32 as i32) != 0 {
            result |= 0x2000_0000;
        }
    } else {
        if (contents & 0x2000_0000u32 as i32) != 0 {
            result |= 0x1000_0000;
        }
        if (contents & 0x0200_0000u32 as i32) != 0 {
            result |= 0x4000_0000;
        }
    }
    result
}

#[cfg(test)]
#[path = "contents_goldens.rs"]
#[allow(dead_code)]
mod contents_goldens;

/// Convert a gameplay mask to the geometry's native flag namespace.
pub fn geometry_mask(policy: TracePolicy, family: CollisionFamily) -> i32 {
    let policy_family = match policy {
        TracePolicy::Q1 => CollisionFamily::Q1,
        TracePolicy::Q2 { .. } => CollisionFamily::Q2,
        TracePolicy::Q3 { .. } => CollisionFamily::Q3,
    };
    if policy_family == family {
        return match policy {
            TracePolicy::Q1 => 0,
            TracePolicy::Q2 { contents_mask } => contents_mask,
            TracePolicy::Q3 { contents_mask } => contents_mask,
        };
    }
    let mut mask = 0i32;
    for bit in 0..32 {
        let flag = 1i32 << bit;
        if contents_block(flag, family, policy) {
            mask |= flag;
        }
    }
    mask
}

/// `actorContents` in `src/world/collision/contents.ts`.
pub fn actor_contents(
    family: CollisionFamily,
    shape: &crate::spatial::ActorCollisionShape,
    contents: i32,
    dead_monster: bool,
    to: CollisionFamily,
) -> i32 {
    if family == CollisionFamily::Q1
        && !matches!(shape, crate::spatial::ActorCollisionShape::Model(_))
        && to != CollisionFamily::Q1
    {
        return if dead_monster {
            0x0400_0000
        } else {
            0x0200_0000
        };
    }
    if dead_monster
        && !matches!(shape, crate::spatial::ActorCollisionShape::Model(_))
        && to == CollisionFamily::Q1
    {
        return -1;
    }
    convert_contents(contents, family, to)
}

/// `convertSurfaceFlags` in `src/world/collision/contents.ts`.
pub fn convert_surface_flags(flags: i32, from: CollisionFamily, to: CollisionFamily) -> i32 {
    if from == to {
        return flags;
    }
    if from == CollisionFamily::Q1 || to == CollisionFamily::Q1 {
        return 0;
    }
    (flags & 0x86)
        | (if from == CollisionFamily::Q2 && to == CollisionFamily::Q3 && (flags & 4) != 0 {
            16
        } else {
            0
        })
}

/// `blocksQ1Contents` in `world/collision/contents.ts`.
pub fn blocks_q1_contents(contents: i32, policy: TracePolicy) -> bool {
    contents_block(contents, CollisionFamily::Q1, policy)
}

pub fn contents_block(contents: i32, family: CollisionFamily, policy: TracePolicy) -> bool {
    match policy {
        TracePolicy::Q1 => convert_contents(contents, family, CollisionFamily::Q1) == -2,
        TracePolicy::Q2 { contents_mask } => {
            (convert_contents(contents, family, CollisionFamily::Q2) & contents_mask) != 0
        }
        TracePolicy::Q3 { contents_mask } => {
            (convert_contents(contents, family, CollisionFamily::Q3) & contents_mask) != 0
        }
    }
}

/// BSP point-contents lookup over plane/clipnode children (Q2/Q3).
#[derive(Clone, Debug)]
pub struct BspGeometry {
    pub planes: Vec<Plane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<i32>,
}

#[derive(Clone, Debug)]
pub struct BspNode {
    pub plane: i32,
    pub children: [i32; 2],
}

pub fn bsp_point_contents(geometry: &BspGeometry, point: Vec3) -> i32 {
    let mut index = 0i32;
    let mut visits = 0usize;
    loop {
        visits += 1;
        assert!(
            visits <= geometry.nodes.len() + geometry.leaves.len(),
            "Cycle in BSP"
        );
        if index < 0 {
            let leaf = (-index - 1) as usize;
            return geometry.leaves.get(leaf).copied().unwrap_or(0);
        }
        let node = geometry
            .nodes
            .get(index as usize)
            .expect("Invalid BSP node");
        let plane = &geometry.planes[node.plane as usize];
        let dist = plane.normal.x * point.x + plane.normal.y * point.y + plane.normal.z * point.z
            - plane.distance;
        index = if dist < 0.0 {
            node.children[1]
        } else {
            node.children[0]
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{plane, vec3};

    #[test]
    fn contents_helpers_match_oracle() {
        for &case in super::contents_goldens::CONTENTS_CASES {
            let mut got = Vec::new();
            match case.name {
                "mask" => {
                    let policy = TracePolicy::Q2 { contents_mask: 0x1 };
                    got.push((
                        "mask-same".to_string(),
                        geometry_mask(policy, CollisionFamily::Q2).to_string(),
                    ));
                    got.push((
                        "mask-cross".to_string(),
                        format!("{:x}", geometry_mask(policy, CollisionFamily::Q3)),
                    ));
                }
                "actor" => {
                    let box_shape = crate::spatial::ActorCollisionShape::Box;
                    let model_shape = crate::spatial::ActorCollisionShape::Model(3);
                    got.push((
                        "actor-alive-q2".to_string(),
                        format!(
                            "{:x}",
                            actor_contents(
                                CollisionFamily::Q1,
                                &box_shape,
                                -2,
                                false,
                                CollisionFamily::Q2
                            )
                        ),
                    ));
                    got.push((
                        "actor-dead-q2".to_string(),
                        format!(
                            "{:x}",
                            actor_contents(
                                CollisionFamily::Q1,
                                &box_shape,
                                -2,
                                true,
                                CollisionFamily::Q2
                            )
                        ),
                    ));
                    got.push((
                        "actor-dead-q1".to_string(),
                        actor_contents(
                            CollisionFamily::Q1,
                            &box_shape,
                            -2,
                            true,
                            CollisionFamily::Q1,
                        )
                        .to_string(),
                    ));
                    got.push((
                        "actor-model-q2".to_string(),
                        format!(
                            "{:x}",
                            actor_contents(
                                CollisionFamily::Q1,
                                &model_shape,
                                -2,
                                true,
                                CollisionFamily::Q2
                            )
                        ),
                    ));
                }
                "flags" => {
                    use crate::collision2::{convert_surface_flags, CollisionFamily};
                    got.push((
                        "flags-same".to_string(),
                        convert_surface_flags(0x86, CollisionFamily::Q2, CollisionFamily::Q2)
                            .to_string(),
                    ));
                    got.push((
                        "flags-q1-out".to_string(),
                        convert_surface_flags(0x86, CollisionFamily::Q1, CollisionFamily::Q2)
                            .to_string(),
                    ));
                    got.push((
                        "flags-q2-q3".to_string(),
                        format!(
                            "{:x}",
                            convert_surface_flags(0x86, CollisionFamily::Q2, CollisionFamily::Q3)
                        ),
                    ));
                    got.push((
                        "flags-q3-q2".to_string(),
                        format!(
                            "{:x}",
                            convert_surface_flags(0x86, CollisionFamily::Q3, CollisionFamily::Q2)
                        ),
                    ));
                }
                _ => panic!("unknown case {}", case.name),
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "contents case {}", case.name);
        }
    }

    #[test]
    fn converts_q1_solid_to_q2() {
        assert_eq!(
            convert_contents(-2, CollisionFamily::Q1, CollisionFamily::Q2),
            1
        );
        assert_eq!(
            convert_contents(1, CollisionFamily::Q2, CollisionFamily::Q1),
            -2
        );
        assert_eq!(
            convert_contents(1, CollisionFamily::Q2, CollisionFamily::Q2),
            1
        );
    }

    #[test]
    fn bsp_lookup() {
        let geometry = BspGeometry {
            planes: vec![plane(vec3(1.0, 0.0, 0.0), 0.0)],
            nodes: vec![BspNode {
                plane: 0,
                children: [-1, -2],
            }],
            leaves: vec![-1, -2],
        };
        assert_eq!(bsp_point_contents(&geometry, vec3(10.0, 0.0, 0.0)), -1);
        assert_eq!(bsp_point_contents(&geometry, vec3(-10.0, 0.0, 0.0)), -2);
    }

    #[test]
    fn blocks_q1_contents_matches_contents_block() {
        assert!(blocks_q1_contents(-2, TracePolicy::Q1));
        assert!(!blocks_q1_contents(-1, TracePolicy::Q1));
        assert!(blocks_q1_contents(-2, TracePolicy::Q2 { contents_mask: 1 }));
        assert!(!blocks_q1_contents(-2, TracePolicy::Q2 { contents_mask: 2 }));
    }
}
