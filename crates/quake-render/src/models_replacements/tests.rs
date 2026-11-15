// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{ResourceProvenance, ResourceResolution};
use quake_contracts::content::GameFamily;
use quake_contracts::math::{Axis, Vec3};

mod repl_goldens;
use repl_goldens::EXPECTED;

fn resource(id: &str) -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: id.to_string(),
        requested_path: id.to_string(),
        provenance: ResourceProvenance::Loose {
            mount: "test".to_string(),
            member_path: id.to_string(),
        },
        digest: id.to_string(),
        byte_length: 0,
        resolution: ResourceResolution::DefaultOrder {
            plan: "test".to_string(),
            rank: 0,
        },
    }
}

fn entity(model: ReplacementKind) -> SceneEntityModel {
    SceneEntityModel {
        resource: resource("orig"),
        transform: crate::transform::ModelTransform {
            origin: Vec3::default(),
            axis: Axis {
                forward: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                left: Vec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
            scale: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        model,
    }
}

fn alias_q1() -> SceneEntityModel {
    entity(ReplacementKind::Q1Mdl {
        replacement: Some(Box::new(ModelReplacement {
            resource: resource("repl"),
            model: ReplacementKind::Other { kind: "q3-md3" },
        })),
    })
}

fn alias_q2() -> SceneEntityModel {
    entity(ReplacementKind::Q2Md2 {
        replacement: Some(Box::new(ModelReplacement {
            resource: resource("r2"),
            model: ReplacementKind::Other { kind: "q2-md2" },
        })),
    })
}

#[test]
fn golden_load() {
    assert_eq!(
        format!(
            "load|{},{},{},{}",
            load_model_replacement(GameFamily::Q1, &DEFAULT_MODEL_REPLACEMENT_POLICY),
            load_model_replacement(GameFamily::Q2, &DEFAULT_MODEL_REPLACEMENT_POLICY),
            load_model_replacement(GameFamily::Q3, &DEFAULT_MODEL_REPLACEMENT_POLICY),
            load_model_replacement(
                GameFamily::Q2,
                &ModelReplacementPolicy {
                    q2_load: false,
                    ..DEFAULT_MODEL_REPLACEMENT_POLICY
                }
            )
        ),
        EXPECTED[0]
    );
}

#[test]
fn golden_select() {
    let repl = replacement_entity(&alias_q1()).unwrap();
    assert_eq!(format!("repl|{:?}", repl.resource.id), EXPECTED[1]);
    assert_eq!(
        {
            let r = replacement_entity(&entity(ReplacementKind::Other { kind: "q3-md3" }));
            format!(
                "repl-other|{}",
                r.map(|e| format!("\"{}\"", e.resource.id))
                    .unwrap_or_else(|| "null".to_string())
            )
        },
        EXPECTED[2]
    );
    let near = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        },
        &DEFAULT_MODEL_REPLACEMENT_POLICY,
        true,
    );
    assert_eq!(format!("near|{}", near.resource.id), EXPECTED[3]);
    let far = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 5000.0,
            y: 0.0,
            z: 0.0,
        },
        &DEFAULT_MODEL_REPLACEMENT_POLICY,
        true,
    );
    assert_eq!(format!("far|{}", far.resource.id), EXPECTED[4]);
    let shadow = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 5000.0,
            y: 0.0,
            z: 0.0,
        },
        &DEFAULT_MODEL_REPLACEMENT_POLICY,
        false,
    );
    assert_eq!(format!("shadow|{}", shadow.resource.id), EXPECTED[5]);
    let off = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        },
        &ModelReplacementPolicy {
            q2_use: false,
            ..DEFAULT_MODEL_REPLACEMENT_POLICY
        },
        true,
    );
    assert_eq!(format!("off|{}", off.resource.id), EXPECTED[6]);
    let explicit = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        },
        &ModelReplacementPolicy {
            distance: Some(50.0),
            ..DEFAULT_MODEL_REPLACEMENT_POLICY
        },
        true,
    );
    assert_eq!(format!("explicit|{}", explicit.resource.id), EXPECTED[7]);
    let zero = select_model_entity(
        &alias_q2(),
        Vec3 {
            x: 5000.0,
            y: 0.0,
            z: 0.0,
        },
        &ModelReplacementPolicy {
            distance: Some(0.0),
            ..DEFAULT_MODEL_REPLACEMENT_POLICY
        },
        true,
    );
    assert_eq!(format!("zero|{}", zero.resource.id), EXPECTED[8]);
}
