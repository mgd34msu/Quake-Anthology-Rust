// SPDX-License-Identifier: GPL-2.0-or-later
//! Line rasterizer oracle tests: fragment stream for a horizontal
//! line against the real TS `rasterizeAliasedLine`.

use crate::cpu_lines::{rasterize_aliased_line, CpuVertex, LineFragment, LineScissor};
use quake_contracts::math::{Vec2, Vec3, Vec4};

fn vertex(position: Vec4) -> CpuVertex {
    CpuVertex {
        position,
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        tex_coord2: Vec2 { x: 0.0, y: 0.0 },
        world_position: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        world_normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

#[test]
fn horizontal_line_fragments() {
    let a = vertex(Vec4 {
        x: -0.5,
        y: 0.0,
        z: 0.5,
        w: 1.0,
    });
    let b = vertex(Vec4 {
        x: 0.5,
        y: 0.0,
        z: 0.5,
        w: 1.0,
    });
    let mut fragments = Vec::new();
    rasterize_aliased_line(
        &a,
        &b,
        64,
        64,
        1.0,
        &LineScissor {
            min_x: 0,
            min_y: 0,
            max_x: 63,
            max_y: 63,
        },
        &mut |fragment: LineFragment| fragments.push(fragment),
    );
    // Bun oracle (rasterizeAliasedLine): ax 16.0, bx 48.0 with endpoint
    // perturbation → 32 fragments, x 16..47, y 32, depth 0.75, eye 1.
    assert_eq!(fragments.len(), 32);
    assert_eq!(fragments[0].x, 16);
    assert_eq!(fragments[0].y, 32);
    assert_eq!(fragments[31].x, 47);
    assert_eq!(fragments[0].depth, 0.75);
    assert_eq!(fragments[0].eye_depth, 1.0);
    assert!(fragments.iter().all(|f| f.y == 32));
    assert!(fragments
        .iter()
        .all(|f| f.depth == 0.75 && f.eye_depth == 1.0));
}

#[test]
fn vertical_line_fragments() {
    let a = vertex(Vec4 {
        x: 0.0,
        y: -0.5,
        z: 0.5,
        w: 1.0,
    });
    let b = vertex(Vec4 {
        x: 0.0,
        y: 0.5,
        z: 0.5,
        w: 1.0,
    });
    let mut fragments = Vec::new();
    rasterize_aliased_line(
        &a,
        &b,
        64,
        64,
        1.0,
        &LineScissor {
            min_x: 0,
            min_y: 0,
            max_x: 63,
            max_y: 63,
        },
        &mut |fragment: LineFragment| fragments.push(fragment),
    );
    // Oracle: 32 fragments; x is not uniform (diamond coverage).
    assert_eq!(fragments.len(), 32);
}

#[test]
fn scissor_rejects_inverted_box() {
    let a = vertex(Vec4 {
        x: -0.5,
        y: 0.0,
        z: 0.5,
        w: 1.0,
    });
    let b = vertex(Vec4 {
        x: 0.5,
        y: 0.0,
        z: 0.5,
        w: 1.0,
    });
    let mut count = 0;
    rasterize_aliased_line(
        &a,
        &b,
        64,
        64,
        1.0,
        &LineScissor {
            min_x: 40,
            min_y: 0,
            max_x: 10,
            max_y: 63,
        },
        &mut |_fragment: LineFragment| count += 1,
    );
    assert_eq!(count, 0);
}
