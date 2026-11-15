// SPDX-License-Identifier: GPL-2.0-or-later
//! Source GL_State bits (port of `src/materials/source-state.ts`).
//! GL_State and GLS_* from id Software's renderer/tr_backend.c and tr_local.h.

use crate::submissions::{AlphaTest, BlendFactor, DepthTest};

/// `SourceStateBit` in `materials/source-state.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceStateBit {
    SrcBlendZero = 0x01,
    SrcBlendOne = 0x02,
    SrcBlendDstColor = 0x03,
    SrcBlendOneMinusDstColor = 0x04,
    SrcBlendSrcAlpha = 0x05,
    SrcBlendOneMinusSrcAlpha = 0x06,
    SrcBlendDstAlpha = 0x07,
    SrcBlendOneMinusDstAlpha = 0x08,
    SrcBlendAlphaSaturate = 0x09,
    SrcBlendBits = 0x0f,
    DstBlendZero = 0x10,
    DstBlendOne = 0x20,
    DstBlendSrcColor = 0x30,
    DstBlendOneMinusSrcColor = 0x40,
    DstBlendSrcAlpha = 0x50,
    DstBlendOneMinusSrcAlpha = 0x60,
    DstBlendDstAlpha = 0x70,
    DstBlendOneMinusDstAlpha = 0x80,
    DstBlendBits = 0xf0,
    DepthMaskTrue = 0x100,
    PolyModeLine = 0x1000,
    DepthTestDisable = 0x10000,
    DepthFuncEqual = 0x20000,
    AtestGt0 = 0x10000000,
    AtestLt80 = 0x20000000,
    AtestGe80 = 0x40000000,
    AtestBits = 0x70000000,
}

impl SourceStateBit {
    pub fn value(self) -> i64 {
        self as i64
    }
}

/// `SourceStateBit.DEFAULT` in `materials/source-state.ts`.
pub const DEFAULT_STATE_BITS: i64 = SourceStateBit::DepthMaskTrue as i64;

fn source_blend_source_bits(factor: BlendFactor) -> Option<i64> {
    match factor {
        BlendFactor::Zero => Some(SourceStateBit::SrcBlendZero.value()),
        BlendFactor::One => Some(SourceStateBit::SrcBlendOne.value()),
        BlendFactor::DstColor => Some(SourceStateBit::SrcBlendDstColor.value()),
        BlendFactor::OneMinusDstColor => Some(SourceStateBit::SrcBlendOneMinusDstColor.value()),
        BlendFactor::SrcAlpha => Some(SourceStateBit::SrcBlendSrcAlpha.value()),
        BlendFactor::OneMinusSrcAlpha => Some(SourceStateBit::SrcBlendOneMinusSrcAlpha.value()),
        BlendFactor::DstAlpha => Some(SourceStateBit::SrcBlendDstAlpha.value()),
        BlendFactor::OneMinusDstAlpha => Some(SourceStateBit::SrcBlendOneMinusDstAlpha.value()),
        BlendFactor::SrcAlphaSaturate => Some(SourceStateBit::SrcBlendAlphaSaturate.value()),
        _ => None,
    }
}

fn destination_blend_bits(factor: BlendFactor) -> Option<i64> {
    match factor {
        BlendFactor::Zero => Some(SourceStateBit::DstBlendZero.value()),
        BlendFactor::One => Some(SourceStateBit::DstBlendOne.value()),
        BlendFactor::SrcColor => Some(SourceStateBit::DstBlendSrcColor.value()),
        BlendFactor::OneMinusSrcColor => Some(SourceStateBit::DstBlendOneMinusSrcColor.value()),
        BlendFactor::SrcAlpha => Some(SourceStateBit::DstBlendSrcAlpha.value()),
        BlendFactor::OneMinusSrcAlpha => Some(SourceStateBit::DstBlendOneMinusSrcAlpha.value()),
        BlendFactor::DstAlpha => Some(SourceStateBit::DstBlendDstAlpha.value()),
        BlendFactor::OneMinusDstAlpha => Some(SourceStateBit::DstBlendOneMinusDstAlpha.value()),
        _ => None,
    }
}

fn alpha_test_bits(alpha_test: AlphaTest) -> i64 {
    match alpha_test {
        AlphaTest::None => 0,
        AlphaTest::Gt0 => SourceStateBit::AtestGt0.value(),
        AlphaTest::Lt128 => SourceStateBit::AtestLt80.value(),
        AlphaTest::Ge128 => SourceStateBit::AtestGe80.value(),
    }
}

/// `sourceStateBits` in `materials/source-state.ts`.
/// Null blend encodes disabled blending; explicit one/zero still enables GL_BLEND.
pub fn source_state_bits(
    depth_test: DepthTest,
    depth_write: bool,
    blend: Option<(BlendFactor, BlendFactor)>,
    alpha_test: AlphaTest,
    polygon_line: bool,
    depth_test_enabled: bool,
) -> Result<i64, String> {
    let mut bits = match depth_test {
        DepthTest::LessEqual => 0,
        DepthTest::Equal => SourceStateBit::DepthFuncEqual.value(),
        DepthTest::Always => {
            return Err("GL_State cannot encode depth function 'always'".to_string());
        }
    };
    if let Some((source, destination)) = blend {
        bits |= source_blend_source_bits(source).expect("blend bits");
        bits |= destination_blend_bits(destination).expect("blend bits");
    }
    if depth_write {
        bits |= SourceStateBit::DepthMaskTrue.value();
    }
    if polygon_line {
        bits |= SourceStateBit::PolyModeLine.value();
    }
    if !depth_test_enabled {
        bits |= SourceStateBit::DepthTestDisable.value();
    }
    Ok(bits | alpha_test_bits(alpha_test))
}

fn source_blend_factor(bits: i64) -> Result<BlendFactor, String> {
    match bits {
        x if x == SourceStateBit::SrcBlendZero.value() => Ok(BlendFactor::Zero),
        x if x == SourceStateBit::SrcBlendOne.value() => Ok(BlendFactor::One),
        x if x == SourceStateBit::SrcBlendDstColor.value() => Ok(BlendFactor::DstColor),
        x if x == SourceStateBit::SrcBlendOneMinusDstColor.value() => {
            Ok(BlendFactor::OneMinusDstColor)
        }
        x if x == SourceStateBit::SrcBlendSrcAlpha.value() => Ok(BlendFactor::SrcAlpha),
        x if x == SourceStateBit::SrcBlendOneMinusSrcAlpha.value() => {
            Ok(BlendFactor::OneMinusSrcAlpha)
        }
        x if x == SourceStateBit::SrcBlendDstAlpha.value() => Ok(BlendFactor::DstAlpha),
        x if x == SourceStateBit::SrcBlendOneMinusDstAlpha.value() => {
            Ok(BlendFactor::OneMinusDstAlpha)
        }
        x if x == SourceStateBit::SrcBlendAlphaSaturate.value() => {
            Ok(BlendFactor::SrcAlphaSaturate)
        }
        _ => Err("GL_State: invalid src blend state bits\n".to_string()),
    }
}

fn destination_blend_factor(bits: i64) -> Result<BlendFactor, String> {
    match bits {
        x if x == SourceStateBit::DstBlendZero.value() => Ok(BlendFactor::Zero),
        x if x == SourceStateBit::DstBlendOne.value() => Ok(BlendFactor::One),
        x if x == SourceStateBit::DstBlendSrcColor.value() => Ok(BlendFactor::SrcColor),
        x if x == SourceStateBit::DstBlendOneMinusSrcColor.value() => {
            Ok(BlendFactor::OneMinusSrcColor)
        }
        x if x == SourceStateBit::DstBlendSrcAlpha.value() => Ok(BlendFactor::SrcAlpha),
        x if x == SourceStateBit::DstBlendOneMinusSrcAlpha.value() => {
            Ok(BlendFactor::OneMinusSrcAlpha)
        }
        x if x == SourceStateBit::DstBlendDstAlpha.value() => Ok(BlendFactor::DstAlpha),
        x if x == SourceStateBit::DstBlendOneMinusDstAlpha.value() => {
            Ok(BlendFactor::OneMinusDstAlpha)
        }
        _ => Err("GL_State: invalid dst blend state bits\n".to_string()),
    }
}

/// `SourceStateChange` in `materials/source-state.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceStateChange {
    DepthFunction {
        value: DepthTest,
    },
    BlendDisabled,
    BlendEnabled {
        source: BlendFactor,
        destination: BlendFactor,
    },
    DepthWrite {
        value: bool,
    },
    PolygonMode {
        value: PolygonMode,
    },
    DepthTest {
        enabled: bool,
    },
    AlphaTest {
        value: AlphaTest,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PolygonMode {
    Fill,
    Line,
}

/// `sourceStateChanges` in `materials/source-state.ts`.
/// Apply each yielded operation before advancing, then commit next only after completion.
pub fn source_state_changes(
    previous: Option<i64>,
    next: i64,
) -> Result<Vec<SourceStateChange>, String> {
    let diff = match previous {
        None => -1,
        Some(previous) => previous ^ next,
    };
    if diff == 0 {
        return Ok(Vec::new());
    }
    let mut changes = Vec::new();
    if diff & SourceStateBit::DepthFuncEqual.value() != 0 {
        changes.push(SourceStateChange::DepthFunction {
            value: if next & SourceStateBit::DepthFuncEqual.value() != 0 {
                DepthTest::Equal
            } else {
                DepthTest::LessEqual
            },
        });
    }
    if diff & (SourceStateBit::SrcBlendBits.value() | SourceStateBit::DstBlendBits.value()) != 0 {
        if next & (SourceStateBit::SrcBlendBits.value() | SourceStateBit::DstBlendBits.value()) != 0
        {
            changes.push(SourceStateChange::BlendEnabled {
                source: source_blend_factor(next & SourceStateBit::SrcBlendBits.value())?,
                destination: destination_blend_factor(next & SourceStateBit::DstBlendBits.value())?,
            });
        } else {
            changes.push(SourceStateChange::BlendDisabled);
        }
    }
    if diff & SourceStateBit::DepthMaskTrue.value() != 0 {
        changes.push(SourceStateChange::DepthWrite {
            value: next & SourceStateBit::DepthMaskTrue.value() != 0,
        });
    }
    if diff & SourceStateBit::PolyModeLine.value() != 0 {
        changes.push(SourceStateChange::PolygonMode {
            value: if next & SourceStateBit::PolyModeLine.value() != 0 {
                PolygonMode::Line
            } else {
                PolygonMode::Fill
            },
        });
    }
    if diff & SourceStateBit::DepthTestDisable.value() != 0 {
        changes.push(SourceStateChange::DepthTest {
            enabled: next & SourceStateBit::DepthTestDisable.value() == 0,
        });
    }
    if diff & SourceStateBit::AtestBits.value() != 0 {
        match next & SourceStateBit::AtestBits.value() {
            x if x == 0 => changes.push(SourceStateChange::AlphaTest {
                value: AlphaTest::None,
            }),
            x if x == SourceStateBit::AtestGt0.value() => {
                changes.push(SourceStateChange::AlphaTest {
                    value: AlphaTest::Gt0,
                })
            }
            x if x == SourceStateBit::AtestLt80.value() => {
                changes.push(SourceStateChange::AlphaTest {
                    value: AlphaTest::Lt128,
                })
            }
            x if x == SourceStateBit::AtestGe80.value() => {
                changes.push(SourceStateChange::AlphaTest {
                    value: AlphaTest::Ge128,
                })
            }
            // The source default is assert(0), a no-op in its NDEBUG release profile.
            _ => {}
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests;
