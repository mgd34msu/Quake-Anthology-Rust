// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::md5::{DecodedMd5Model, Md5Animation, Md5AnimationFrame, SkeletonJointPose};
use quake_core::math::BoundsOut;

mod repl_goldens;
use repl_goldens::EXPECTED;

fn md5_model(frame_count: usize) -> DecodedMd5Model {
    DecodedMd5Model {
        mesh_source: "mesh.md5mesh".into(),
        mesh_command_line: String::new(),
        mesh_joints: Vec::new(),
        bind_pose: Vec::new(),
        animation: Md5Animation {
            source: "anim.md5anim".into(),
            command_line: String::new(),
            frame_rate: 15,
            hierarchy: Vec::new(),
            base_frame: Vec::new(),
            frames: (0..frame_count)
                .map(|_| Md5AnimationFrame {
                    bounds: BoundsOut {
                        min: Default::default(),
                        max: Default::default(),
                    },
                    components: Vec::new(),
                    local_joints: Vec::new(),
                    joints: Vec::new(),
                })
                .collect(),
            scale_source: None,
            diagnostics: Vec::new(),
        },
    }
}

#[test]
fn golden_paths() {
    let p = md5_paths_for("progs/zeus.md2", "q1");
    assert_eq!(
        format!(
            "paths|{{\"meshPath\":\"{}\",\"animPath\":\"{}\",\"scalePath\":\"{}\"}}",
            p.mesh_path, p.anim_path, p.scale_path
        ),
        EXPECTED[0]
    );
    let p = md5_paths_for("players/hitler.md2", "q2");
    assert_eq!(
        format!(
            "paths2|{{\"meshPath\":\"{}\",\"animPath\":\"{}\",\"scalePath\":\"{}\"}}",
            p.mesh_path, p.anim_path, p.scale_path
        ),
        EXPECTED[1]
    );
    let p = md5_paths_for("a/b/c", "q1");
    assert_eq!(
        format!(
            "path3|{{\"meshPath\":\"{}\",\"animPath\":\"{}\",\"scalePath\":\"{}\"}}",
            p.mesh_path, p.anim_path, p.scale_path
        ),
        EXPECTED[2]
    );
    assert_eq!(
        format!("skinpath|{}", md5_skin_path_for("baseq2/players/nose.md2")),
        EXPECTED[3]
    );
    let allow = format!(
        "allow|{}, {}, {}, {}, {}",
        md5_replacement_allowed(Some(1), Some(2)),
        md5_replacement_allowed(Some(2), Some(2)),
        md5_replacement_allowed(Some(2), Some(1)),
        md5_replacement_allowed(None, Some(1)),
        md5_replacement_allowed(Some(2), None)
    );
    assert_eq!(allow.replace(", ", ","), EXPECTED[4]);
    assert_eq!(
        format!(
            "q1skin|{},{},{}",
            q1_md5_skin_path("weapon", 3, 1).unwrap(),
            q1_md5_skin_path("a", 0, 0).unwrap(),
            q1_md5_skin_path("b", 12, 5).unwrap()
        ),
        EXPECTED[5]
    );
}

#[test]
fn timing_shapes() {
    let model2 = md5_model(2);
    assert_eq!(
        q1_md5_animation_timing(2, &model2),
        ReplacementAnimationTiming::EntityFrame
    );
    // A 3-frame alias on a 2-frame MD5 sheet uses the timed-frame flap.
    assert_eq!(
        q1_md5_animation_timing(3, &model2),
        ReplacementAnimationTiming::ElapsedTime { frame_rate: 2 }
    );
    // And a 2-frame alias on a 3-frame sheet does the same here.
    let model3 = md5_model(3);
    assert_eq!(
        q1_md5_animation_timing(2, &model3),
        ReplacementAnimationTiming::ElapsedTime { frame_rate: 2 }
    );
}

#[test]
fn md2_replacement_skins_shape() {
    let sel = md2_replacement_skins(
        &["players/nose.md2".to_string()],
        7,
        Some("base"),
        vec!["d".to_string()],
    );
    assert_eq!(sel.skins, vec!["players/md5/nose.md2"]);
    assert_eq!(sel.source_frame_count, 7);
    assert_eq!(sel.scale_source.as_deref(), Some("base"));
    assert_eq!(sel.diagnostics, vec!["d".to_string()]);
    // q1Mesh groups: one Single skin per shader, md5 path naming.
    let groups = q1_mesh_skin_groups(&["weapon".to_string()], &[Q1SkinKind::Single]);
    assert_eq!(
        groups,
        vec![vec![Q1TimedSkin::Single {
            frame: "progs/weapon_00_00".into()
        }]]
    );
    let _ = SkeletonJointPose {
        position: Default::default(),
        orientation: Default::default(),
        scale: 1.0,
    };
}
