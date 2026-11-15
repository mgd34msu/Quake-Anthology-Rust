// SPDX-License-Identifier: GPL-2.0-or-later
//! GL_State and GLS_* from id Software's renderer/tr_backend.c and
//! tr_local.h. Port of `src/materials/source-state.ts`.

use crate::submissions::{AlphaTest, BlendFactor, DepthTest};
use quake_core::common_parse::{CommonError, CommonErrorCode};

/// `SourceStateBit` in `materials/source-state.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStateBit {
    SrcblendZero = 0x0000_0001,
    SrcblendOne = 0x0000_0002,
    SrcblendDstColor = 0x0000_0003,
    SrcblendOneMinusDstColor = 0x0000_0004,
    SrcblendSrcAlpha = 0x0000_0005,
    SrcblendOneMinusSrcAlpha = 0x0000_0006,
    SrcblendDstAlpha = 0x0000_0007,
    SrcblendOneMinusDstAlpha = 0x0000_0008,
    SrcblendAlphaSaturate = 0x0000_0009,
    SrcblendBits = 0x0000_000f,
    DstblendZero = 0x0000_0010,
    DstblendOne = 0x0000_0020,
    DstblendSrcColor = 0x0000_0030,
    DstblendOneMinusSrcColor = 0x0000_0040,
    DstblendSrcAlpha = 0x0000_0050,
    DstblendOneMinusSrcAlpha = 0x0000_0060,
    DstblendDstAlpha = 0x0000_0070,
    DstblendOneMinusDstAlpha = 0x0000_0080,
    DstblendBits = 0x0000_00f0,
    DepthmaskTrue = 0x0000_0100,
    PolymodeLine = 0x0000_1000,
    DepthtestDisable = 0x0001_0000,
    DepthfuncEqual = 0x0002_0000,
    AtestGt0 = 0x1000_0000,
    AtestLt80 = 0x2000_0000,
    AtestGe80 = 0x4000_0000,
    AtestBits = 0x7000_0000,
}

impl SourceStateBit {
    /// `SourceStateBit.DEFAULT` (alias of `DEPTHMASK_TRUE`).
    pub const DEFAULT: SourceStateBits = SourceStateBit::DepthmaskTrue as SourceStateBits;
}

pub type SourceStateBits = u32;

/// `SourceStateInput` in `materials/source-state.ts` (null blend encodes
/// disabled blending; explicit one/zero still enables GL_BLEND).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceStateInput {
    pub depth_test: DepthTest,
    pub depth_write: bool,
    pub blend: Option<(BlendFactor, BlendFactor)>,
    pub alpha_test: AlphaTest,
}

/// `SourceStateChange` in `materials/source-state.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SourceStateChange {
    DepthFunction(DepthTest),
    BlendDisabled,
    BlendEnabled {
        source: BlendFactor,
        destination: BlendFactor,
    },
    DepthWrite(bool),
    PolygonMode(PolygonMode),
    DepthTest(bool),
    AlphaTest(AlphaTest),
}

/// `polygonMode` half of `SourceStateChange`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolygonMode {
    Fill,
    Line,
}

fn blend_bits(factor: BlendFactor) -> SourceStateBits {
    match factor {
        BlendFactor::Zero => SourceStateBit::SrcblendZero as SourceStateBits,
        BlendFactor::One => SourceStateBit::SrcblendOne as SourceStateBits,
        BlendFactor::DstColor => SourceStateBit::SrcblendDstColor as SourceStateBits,
        BlendFactor::OneMinusDstColor => {
            SourceStateBit::SrcblendOneMinusDstColor as SourceStateBits
        }
        BlendFactor::SrcAlpha => SourceStateBit::SrcblendSrcAlpha as SourceStateBits,
        BlendFactor::OneMinusSrcAlpha => {
            SourceStateBit::SrcblendOneMinusSrcAlpha as SourceStateBits
        }
        BlendFactor::DstAlpha => SourceStateBit::SrcblendDstAlpha as SourceStateBits,
        BlendFactor::OneMinusDstAlpha => {
            SourceStateBit::SrcblendOneMinusDstAlpha as SourceStateBits
        }
        BlendFactor::SrcAlphaSaturate => SourceStateBit::SrcblendAlphaSaturate as SourceStateBits,
        BlendFactor::SrcColor => 0,
        BlendFactor::OneMinusSrcColor => 0,
    }
}

fn destination_bits(factor: BlendFactor) -> SourceStateBits {
    match factor {
        BlendFactor::Zero => SourceStateBit::DstblendZero as SourceStateBits,
        BlendFactor::One => SourceStateBit::DstblendOne as SourceStateBits,
        BlendFactor::SrcColor => SourceStateBit::DstblendSrcColor as SourceStateBits,
        BlendFactor::OneMinusSrcColor => {
            SourceStateBit::DstblendOneMinusSrcColor as SourceStateBits
        }
        BlendFactor::SrcAlpha => SourceStateBit::DstblendSrcAlpha as SourceStateBits,
        BlendFactor::OneMinusSrcAlpha => {
            SourceStateBit::DstblendOneMinusSrcAlpha as SourceStateBits
        }
        BlendFactor::DstAlpha => SourceStateBit::DstblendDstAlpha as SourceStateBits,
        BlendFactor::OneMinusDstAlpha => {
            SourceStateBit::DstblendOneMinusDstAlpha as SourceStateBits
        }
        BlendFactor::DstColor => 0,
        BlendFactor::OneMinusDstColor => 0,
        BlendFactor::SrcAlphaSaturate => 0,
    }
}

/// `sourceStateBits` in `materials/source-state.ts`.
pub fn source_state_bits(
    input: SourceStateInput,
    polygon_mode: PolygonMode,
    depth_test_enabled: bool,
) -> Result<SourceStateBits, String> {
    let mut bits: SourceStateBits = match input.depth_test {
        DepthTest::LessEqual => 0,
        DepthTest::Equal => SourceStateBit::DepthfuncEqual as SourceStateBits,
        DepthTest::Always => {
            return Err(format!(
                "RangeError: GL_State cannot encode depth function 'always'"
            ))
        }
    };
    if let Some((source, destination)) = input.blend {
        bits |= blend_bits(source) | destination_bits(destination);
    }
    if input.depth_write {
        bits |= SourceStateBit::DepthmaskTrue as SourceStateBits;
    }
    if polygon_mode == PolygonMode::Line {
        bits |= SourceStateBit::PolymodeLine as SourceStateBits;
    }
    if !depth_test_enabled {
        bits |= SourceStateBit::DepthtestDisable as SourceStateBits;
    }
    bits |= match input.alpha_test {
        AlphaTest::None => 0,
        AlphaTest::Gt0 => SourceStateBit::AtestGt0 as SourceStateBits,
        AlphaTest::Lt128 => SourceStateBit::AtestLt80 as SourceStateBits,
        AlphaTest::Ge128 => SourceStateBit::AtestGe80 as SourceStateBits,
    };
    Ok(bits)
}

fn source_blend_factor(bits: SourceStateBits) -> Result<BlendFactor, String> {
    match bits {
        x if x == SourceStateBit::SrcblendZero as SourceStateBits => Ok(BlendFactor::Zero),
        x if x == SourceStateBit::SrcblendOne as SourceStateBits => Ok(BlendFactor::One),
        x if x == SourceStateBit::SrcblendDstColor as SourceStateBits => Ok(BlendFactor::DstColor),
        x if x == SourceStateBit::SrcblendOneMinusDstColor as SourceStateBits => {
            Ok(BlendFactor::OneMinusDstColor)
        }
        x if x == SourceStateBit::SrcblendSrcAlpha as SourceStateBits => Ok(BlendFactor::SrcAlpha),
        x if x == SourceStateBit::SrcblendOneMinusSrcAlpha as SourceStateBits => {
            Ok(BlendFactor::OneMinusSrcAlpha)
        }
        x if x == SourceStateBit::SrcblendDstAlpha as SourceStateBits => Ok(BlendFactor::DstAlpha),
        x if x == SourceStateBit::SrcblendOneMinusDstAlpha as SourceStateBits => {
            Ok(BlendFactor::OneMinusDstAlpha)
        }
        x if x == SourceStateBit::SrcblendAlphaSaturate as SourceStateBits => {
            Ok(BlendFactor::SrcAlphaSaturate)
        }
        _ => Err(CommonError::new(
            CommonErrorCode::Drop,
            "GL_State: invalid src blend state bits\n",
        )
        .to_string()),
    }
}

fn destination_blend_factor(bits: SourceStateBits) -> Result<BlendFactor, String> {
    match bits {
        x if x == SourceStateBit::DstblendZero as SourceStateBits => Ok(BlendFactor::Zero),
        x if x == SourceStateBit::DstblendOne as SourceStateBits => Ok(BlendFactor::One),
        x if x == SourceStateBit::DstblendSrcColor as SourceStateBits => Ok(BlendFactor::SrcColor),
        x if x == SourceStateBit::DstblendOneMinusSrcColor as SourceStateBits => {
            Ok(BlendFactor::OneMinusSrcColor)
        }
        x if x == SourceStateBit::DstblendSrcAlpha as SourceStateBits => Ok(BlendFactor::SrcAlpha),
        x if x == SourceStateBit::DstblendOneMinusSrcAlpha as SourceStateBits => {
            Ok(BlendFactor::OneMinusSrcAlpha)
        }
        x if x == SourceStateBit::DstblendDstAlpha as SourceStateBits => Ok(BlendFactor::DstAlpha),
        x if x == SourceStateBit::DstblendOneMinusDstAlpha as SourceStateBits => {
            Ok(BlendFactor::OneMinusDstAlpha)
        }
        _ => Err(CommonError::new(
            CommonErrorCode::Drop,
            "GL_State: invalid dst blend state bits\n",
        )
        .to_string()),
    }
}

/// `sourceStateChanges` in `materials/source-state.ts` (apply each
/// yielded operation before advancing, then commit next only after
/// completion).
pub fn source_state_changes(
    previous: Option<SourceStateBits>,
    next: SourceStateBits,
) -> Result<Vec<SourceStateChange>, String> {
    let diff: SourceStateBits = previous.map_or(u32::MAX, |prev| prev ^ next);
    if diff == 0 {
        return Ok(vec![]);
    }
    let mut changes = Vec::new();
    if diff & SourceStateBit::DepthfuncEqual as SourceStateBits != 0 {
        changes.push(SourceStateChange::DepthFunction(
            if next & SourceStateBit::DepthfuncEqual as SourceStateBits != 0 {
                DepthTest::Equal
            } else {
                DepthTest::LessEqual
            },
        ));
    }
    let blend_bits_all = (SourceStateBit::SrcblendBits as SourceStateBits)
        | (SourceStateBit::DstblendBits as SourceStateBits);
    if diff & blend_bits_all != 0 {
        if next & blend_bits_all != 0 {
            let source =
                source_blend_factor(next & SourceStateBit::SrcblendBits as SourceStateBits)?;
            let destination =
                destination_blend_factor(next & SourceStateBit::DstblendBits as SourceStateBits)?;
            changes.push(SourceStateChange::BlendEnabled {
                source,
                destination,
            });
        } else {
            changes.push(SourceStateChange::BlendDisabled);
        }
    }
    if diff & SourceStateBit::DepthmaskTrue as SourceStateBits != 0 {
        changes.push(SourceStateChange::DepthWrite(
            next & SourceStateBit::DepthmaskTrue as SourceStateBits != 0,
        ));
    }
    if diff & SourceStateBit::PolymodeLine as SourceStateBits != 0 {
        changes.push(SourceStateChange::PolygonMode(
            if next & SourceStateBit::PolymodeLine as SourceStateBits != 0 {
                PolygonMode::Line
            } else {
                PolygonMode::Fill
            },
        ));
    }
    if diff & SourceStateBit::DepthtestDisable as SourceStateBits != 0 {
        // `depth-test` changes have no direct rasterizer-side representation
        // beyond enablement; they are sequenced here for parity.
        changes.push(SourceStateChange::DepthTest(
            next & SourceStateBit::DepthtestDisable as SourceStateBits == 0,
        ));
    }
    if diff & SourceStateBit::AtestBits as SourceStateBits != 0 {
        match next & SourceStateBit::AtestBits as SourceStateBits {
            0 => changes.push(SourceStateChange::AlphaTest(AlphaTest::None)),
            x if x == SourceStateBit::AtestGt0 as SourceStateBits => {
                changes.push(SourceStateChange::AlphaTest(AlphaTest::Gt0))
            }
            x if x == SourceStateBit::AtestLt80 as SourceStateBits => {
                changes.push(SourceStateChange::AlphaTest(AlphaTest::Lt128))
            }
            x if x == SourceStateBit::AtestGe80 as SourceStateBits => {
                changes.push(SourceStateChange::AlphaTest(AlphaTest::Ge128))
            }
            // The source default is assert(0), a no-op in its NDEBUG
            // release profile: emit nothing for the impossible bits.
            _ => {}
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests;
