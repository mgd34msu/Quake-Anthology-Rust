use crate::source_state::*;
use crate::submissions::{AlphaTest, BlendFactor, DepthTest};

#[test]
fn default_bits() {
    let bits = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::LessEqual,
            depth_write: true,
            blend: None,
            alpha_test: AlphaTest::None,
        },
        PolygonMode::Fill,
        true,
    )
    .expect("default");
    assert_eq!(bits, SourceStateBit::DEFAULT);
}

#[test]
fn encoding_covers_each_input() {
    let bits = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::Equal,
            depth_write: false,
            blend: Some((BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha)),
            alpha_test: AlphaTest::Gt0,
        },
        PolygonMode::Line,
        false,
    )
    .expect("encoded");
    assert_eq!(
        bits,
        (SourceStateBit::DepthfuncEqual as SourceStateBits)
            | (SourceStateBit::SrcblendSrcAlpha as SourceStateBits)
            | (SourceStateBit::DstblendOneMinusSrcAlpha as SourceStateBits)
            | (SourceStateBit::PolymodeLine as SourceStateBits)
            | (SourceStateBit::DepthtestDisable as SourceStateBits)
            | (SourceStateBit::AtestGt0 as SourceStateBits)
    );
}

#[test]
fn invalid_depth_function_errors() {
    let err = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::Always,
            depth_write: true,
            blend: None,
            alpha_test: AlphaTest::None,
        },
        PolygonMode::Fill,
        true,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: GL_State cannot encode depth function 'always'"
    );
}

#[test]
fn identical_bits_yield_no_changes() {
    let changes = source_state_changes(Some(0x100_u32), 0x100_u32).expect("diff");
    assert!(changes.is_empty());
}

#[test]
fn null_previous_emits_everything() {
    let next = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::Equal,
            depth_write: true,
            blend: Some((BlendFactor::One, BlendFactor::One)),
            alpha_test: AlphaTest::Ge128,
        },
        PolygonMode::Line,
        true,
    )
    .expect("next");
    let changes = source_state_changes(None, next).expect("changes");
    assert_eq!(
        changes,
        vec![
            SourceStateChange::DepthFunction(DepthTest::Equal),
            SourceStateChange::BlendEnabled {
                source: BlendFactor::One,
                destination: BlendFactor::One,
            },
            SourceStateChange::DepthWrite(true),
            SourceStateChange::PolygonMode(PolygonMode::Line),
            SourceStateChange::DepthTest(true),
            SourceStateChange::AlphaTest(AlphaTest::Ge128),
        ]
    );
}

#[test]
fn blend_disable_when_no_bits() {
    let previous = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::LessEqual,
            depth_write: true,
            blend: Some((BlendFactor::One, BlendFactor::Zero)),
            alpha_test: AlphaTest::None,
        },
        PolygonMode::Fill,
        true,
    )
    .expect("previous");
    let next = source_state_bits(
        SourceStateInput {
            depth_test: DepthTest::LessEqual,
            depth_write: true,
            blend: None,
            alpha_test: AlphaTest::None,
        },
        PolygonMode::Fill,
        true,
    )
    .expect("next");
    let changes = source_state_changes(Some(previous), next).expect("changes");
    assert_eq!(changes, vec![SourceStateChange::BlendDisabled]);
}

#[test]
fn drop_errors_text() {
    let err = source_blend_factor(0x9999_u32).unwrap_err();
    assert_eq!(err, "GL_State: invalid src blend state bits\n");
}
