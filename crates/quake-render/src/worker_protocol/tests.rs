// SPDX-License-Identifier: GPL-2.0-or-later
//! Worker protocol tests: encoder/decoder round trips, acknowledgment
//! flow, owner checks, and verbatim error strings against
//! `src/render/worker-protocol.ts` semantics.

use crate::resources::{
    ImageContentLevel, ImageLevel, ImageResourceOperation, RenderImage, RendererImage,
    RendererImageSource, RendererResourceOwner, ResolvedResourceReference, TextureFilter,
    TextureSampling,
};
use crate::submissions::{
    BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, DynamicImageSource, RenderVertex,
    TextureBinding,
};
use crate::worker_protocol::{
    decode_image_level, wire_record, WireDecoder, WireEncoder, WireError, WireValue,
};
use quake_contracts::math::{Vec2, Vec4};
use std::rc::Rc;

fn owner() -> Rc<RendererResourceOwner> {
    Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("proto-test")
            .session()
            .clone(),
        generation: 1,
    })
}

fn image(owner: &Rc<RendererResourceOwner>, ordinal: u64) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: owner.clone(),
        ordinal,
        source: RendererImageSource::Generated {
            name: "x".to_string(),
        },
        width: 4,
        height: 4,
    })
}

fn create_op(image: Rc<RendererImage>) -> ImageResourceOperation {
    ImageResourceOperation::CreateImage {
        image,
        content: RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 1,
                height: 1,
                pixels: vec![0, 0, 0, 0],
            }],
            border_color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
        },
        sampling: TextureSampling {
            wrap_repeat: false,
            filter: TextureFilter::Nearest,
        },
    }
}

fn palette_source() -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: "resource:render-worker-palette".to_string(),
        requested_path: "palette".to_string(),
        provenance: crate::resources::ResourceProvenance::Loose {
            mount: "m".to_string(),
            member_path: "palette".to_string(),
        },
        digest: "sha256:test".to_string(),
        byte_length: 768,
        resolution: crate::resources::ResourceResolution::DefaultOrder {
            plan: "plan".to_string(),
            rank: 0,
        },
    }
}

fn decoder(owner: Rc<RendererResourceOwner>) -> WireDecoder {
    WireDecoder::new(
        owner,
        Box::new(|token, apply| {
            apply(&ImageResourceOperation::TextureMode {
                filter: TextureFilter::Nearest,
            });
            WireValue::record(vec![
                ("ordinal", WireValue::Number(token as f64)),
                ("width", WireValue::Number(1.0)),
                ("height", WireValue::Number(1.0)),
                ("name", WireValue::text("resolved")),
            ])
        }),
        palette_source(),
    )
}

fn batch_with(texture: TextureBinding) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(texture),
        state: crate::submissions::RenderState {
            blend_source: crate::submissions::BlendFactor::SrcAlpha,
            blend_destination: crate::submissions::BlendFactor::OneMinusSrcAlpha,
            depth_test: crate::submissions::DepthTest::Always,
            depth_write: false,
            alpha_test: crate::submissions::AlphaTest::None,
            cull: crate::submissions::CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: crate::submissions::BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: vec![
                RenderVertex {
                    position: Vec4 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 1.0,
                    },
                    tex_coord: Vec2 { x: 0.0, y: 0.0 },
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                },
                RenderVertex {
                    position: Vec4 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                        w: 1.0,
                    },
                    tex_coord: Vec2 { x: 1.0, y: 0.0 },
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                },
                RenderVertex {
                    position: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 0.0,
                        w: 1.0,
                    },
                    tex_coord: Vec2 { x: 1.0, y: 1.0 },
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                },
            ],
        },
    }
}

#[test]
fn record_rejects_worker_failure() {
    assert_eq!(
        wire_record(&WireValue::record(vec![(
            "workerFailure",
            WireValue::text("encoding broke")
        )])),
        Err(WireError("encoding broke".to_string()))
    );
    assert_eq!(
        wire_record(&WireValue::record(vec![("workerFailure", WireValue::Null)])),
        Err(WireError("Renderer encoding failed".to_string()))
    );
}

#[test]
fn image_encode_decode_round_trip() {
    let owner = owner();
    let img = image(&owner, 7);
    let mut encoder = WireEncoder::new(owner.clone());
    let wire = encoder.image(&img);
    let fields = wire_record(&wire).expect("image record");
    assert_eq!(
        fields
            .iter()
            .find(|(name, _)| name == "name")
            .map(|(_, value)| value),
        Some(&WireValue::text("x"))
    );
    let mut dec = decoder(owner);
    let decoded = dec.image(&wire).expect("decode image");
    assert_eq!(decoded.ordinal, 7);
    assert_eq!(decoded.width, 4);
    assert_eq!(decoded.height, 4);
    // Repeat decode returns the same Rc (identity).
    let again = dec.image(&wire).expect("decode again");
    assert!(Rc::ptr_eq(&decoded, &again));
    // Metadata drift is rejected verbatim.
    let drift = WireValue::record(vec![
        ("ordinal", WireValue::Number(7.0)),
        ("width", WireValue::Number(9.0)),
        ("height", WireValue::Number(4.0)),
        ("name", WireValue::text("x")),
    ]);
    assert_eq!(
        dec.image(&drift),
        Err(WireError("Renderer image metadata changed".to_string()))
    );
}

#[test]
fn image_operation_acknowledge_flow() {
    let owner = owner();
    let img = image(&owner, 5);
    let operation = create_op(img.clone());
    let mut encoder = WireEncoder::new(owner.clone());
    let wire = encoder.image_operation(&operation);
    let fields = wire_record(&wire).expect("wire op");
    let token = fields
        .iter()
        .find(|(name, _)| name == "acknowledgment")
        .map(|(_, value)| value)
        .expect("acknowledgment key");
    let WireValue::Number(next) = token else {
        panic!("acknowledgment number");
    };
    let token = *next as u64;
    assert_eq!(token, 1, "first acknowledgment is 1");
    let mut dec = decoder(owner.clone());
    let decoded = dec.image_operation(&wire).expect("decode op");
    assert_eq!(*decoded, operation);
    assert_eq!(dec.acknowledgment(&decoded), Ok(1));
    assert_eq!(encoder.acknowledge(token), Ok(operation));
    assert_eq!(
        encoder.acknowledge(token),
        Err(WireError(
            "Unknown renderer image acknowledgment".to_string()
        ))
    );
}

#[test]
fn texture_mode_op_carries_no_image_key() {
    let owner = owner();
    let mut encoder = WireEncoder::new(owner);
    let wire = encoder.image_operation(&ImageResourceOperation::TextureMode {
        filter: TextureFilter::Linear,
    });
    assert!(wire.get("image").is_none());
    assert!(wire.get("acknowledgment").is_some());
}

#[test]
fn dynamic_binding_token_round_trip() {
    let owner = owner();
    let mut encoder = WireEncoder::new(owner.clone());
    let binding = TextureBinding::DynamicImage {
        source: Rc::new(DynamicImageSource { id: 42 }),
    };
    let wire = encoder.binding(&binding);
    assert_eq!(
        wire.get("token"),
        Some(&WireValue::Number(1.0)),
        "first dynamic token is 1"
    );
    // Same source reuses the token.
    assert_eq!(encoder.binding(&binding), wire);
    let mut dec = decoder(owner);
    let decoded = dec.binding(&wire).expect("decode binding");
    // The decoder mints a synthetic source keyed by the wire token.
    assert_eq!(
        decoded,
        TextureBinding::DynamicImage {
            source: Rc::new(DynamicImageSource { id: 1 }),
        }
    );
    // Encoder-side token resolution matches the wire contract.
    let source = encoder.source(1).expect("token 1 source");
    assert_eq!(source.id, 42);
    assert_eq!(
        encoder.source(9),
        Err(WireError("Unknown renderer dynamic token".to_string()))
    );
}

#[test]
fn single_batch_wire_round_trip() {
    let owner = owner();
    let img = image(&owner, 3);
    let mut encoder = WireEncoder::new(owner.clone());
    let batch = batch_with(TextureBinding::BindImage {
        image: Rc::new(crate::submissions::RendererImage { ordinal: 3 }),
    });
    // Register the image on the wire first (bind-image references it).
    encoder.image(&img);
    let wire = encoder.batch(&batch);
    let mut dec = decoder(owner);
    let decoded = dec.batch(&wire).expect("decode batch");
    assert_eq!(decoded.indices, vec![0, 1, 2]);
    assert_eq!(
        &*decoded.texture,
        &TextureBinding::BindImage {
            image: Rc::new(crate::submissions::RendererImage { ordinal: 3 }),
        }
    );
    let BatchTexturing::Single { vertices } = &decoded.texturing else {
        panic!("single texturing");
    };
    assert_eq!(vertices.len(), 3);
    assert_eq!(vertices[1].position.x, 1.0);
    assert_eq!(vertices[1].tex_coord.x, 1.0);
    assert_eq!(vertices[2].position.y, 1.0);
}

#[test]
fn decode_image_level_checks() {
    let good = WireValue::record(vec![
        ("width", WireValue::Number(2.0)),
        ("height", WireValue::Number(1.0)),
        ("pixels", WireValue::U8(vec![1, 2, 3, 4, 5, 6, 7, 8])),
    ]);
    let level = decode_image_level(&good).expect("good level");
    assert_eq!(level.pixels.len(), 8);
    let bad = WireValue::record(vec![
        ("width", WireValue::Number(2.0)),
        ("height", WireValue::Number(2.0)),
        ("pixels", WireValue::U8(vec![1, 2, 3, 4])),
    ]);
    assert_eq!(
        decode_image_level(&bad),
        Err(WireError("Invalid renderer RGBA readback".to_string()))
    );
}

#[test]
fn foreign_owner_encodes_worker_failure() {
    let owner_a = owner();
    let owner_b = Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("other")
            .session()
            .clone(),
        generation: 1,
    });
    let img = image(&owner_b, 7);
    let mut encoder = WireEncoder::new(owner_a);
    let wire = encoder.image(&img);
    assert_eq!(
        wire.get("workerFailure"),
        Some(&WireValue::text(
            "Image belongs to another renderer lifetime"
        ))
    );
}

#[test]
fn release_acknowledge_drops_the_handle() {
    let owner = owner();
    let img = image(&owner, 5);
    let mut encoder = WireEncoder::new(owner.clone());
    let created = encoder.image_operation(&create_op(img.clone()));
    assert!(created.get("image").is_some());
    let release =
        encoder.image_operation(&ImageResourceOperation::ReleaseImage { image: img.clone() });
    let fields = wire_record(&release).expect("release wire");
    let token = match fields
        .iter()
        .find(|(name, _)| name == "acknowledgment")
        .map(|(_, value)| value)
    {
        Some(WireValue::Number(next)) => *next as u64,
        _ => panic!("acknowledgment number"),
    };
    assert_eq!(
        encoder.acknowledge(token),
        Ok(ImageResourceOperation::ReleaseImage { image: img.clone() })
    );
    assert_eq!(
        encoder.original_image(5),
        Err(WireError("Unknown renderer image ordinal".to_string()))
    );
}
