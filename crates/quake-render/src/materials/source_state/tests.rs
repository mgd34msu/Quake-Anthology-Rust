// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

#[test]
fn state_bits_and_changes() {
    let bits = source_state_bits(
        DepthTest::LessEqual,
        true,
        None,
        AlphaTest::None,
        false,
        true,
    )
    .expect("bits");
    assert_eq!(bits, SourceStateBit::DepthMaskTrue.value());
    let blended = source_state_bits(
        DepthTest::Equal,
        false,
        Some((BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha)),
        AlphaTest::Gt0,
        false,
        true,
    )
    .expect("blended");
    assert_eq!(
        blended,
        (SourceStateBit::DepthFuncEqual.value()
            | SourceStateBit::SrcBlendSrcAlpha.value()
            | SourceStateBit::DstBlendOneMinusSrcAlpha.value()
            | SourceStateBit::AtestGt0.value())
    );
    let changes = source_state_changes(None, blended).expect("changes");
    assert!(changes.contains(&SourceStateChange::DepthFunction {
        value: DepthTest::Equal
    }));
    assert!(changes.contains(&SourceStateChange::BlendEnabled {
        source: BlendFactor::SrcAlpha,
        destination: BlendFactor::OneMinusSrcAlpha
    }));
    assert!(changes.contains(&SourceStateChange::AlphaTest {
        value: AlphaTest::Gt0
    }));
    assert!(source_state_changes(Some(blended), blended)
        .expect("same")
        .is_empty());
}
