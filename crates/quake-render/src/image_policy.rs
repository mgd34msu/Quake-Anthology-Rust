// SPDX-License-Identifier: GPL-2.0-or-later
//! Image policy snapshot and format parsing (port of
//! `src/render/scene/image-policy.ts`).

use quake_core::common_parse::{parse_q2_token, LegacyParseState};

/// `ImageUsage` in `render/scene/image-policy.ts`.
pub type ImageUsage = &'static str;
/// `ImageFormat` in `render/scene/image-policy.ts`.
pub type ImageFormat = &'static str;

/// `ImagePolicy` in `render/scene/image-policy.ts`. `formats: undefined`
/// means every format is accepted.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePolicy {
    pub override_level: i64,
    pub override_usages: Vec<ImageUsage>,
    pub formats: Option<Vec<ImageFormat>>,
}

const FORMATS: [ImageFormat; 6] = ["png", "jpg", "tga", "jpeg", "bmp", "gif"];

// the reference port ref_gl/gl_local.ts ImagetypeT ABI, not q2repro's six-type enum.
const USAGE_BITS: [(ImageUsage, i64); 5] = [
    ("skin", 1),
    ("sprite", 2),
    ("wall", 4),
    ("picture", 8),
    ("sky", 16),
];

fn push_format(result: &mut Vec<ImageFormat>, format: ImageFormat) {
    if !result.contains(&format) {
        result.push(format);
    }
}

/// `parseImageFormats` in `render/scene/image-policy.ts`: named tokens, then
/// legacy single-letter initials.
pub fn parse_image_formats(value: &str) -> Vec<ImageFormat> {
    let mut result: Vec<ImageFormat> = Vec::new();
    let mut state = LegacyParseState::new(value);
    while state.index < value.chars().count() {
        let start = state.index;
        let word = parse_q2_token(&mut state).to_lowercase();
        if state.index == start {
            break;
        }
        if let Some(exact) = FORMATS.iter().find(|format| **format == word) {
            push_format(&mut result, exact);
            continue;
        }
        for letter in word.chars() {
            if let Some(format) = FORMATS
                .iter()
                .find(|format| format.chars().next().is_some_and(|first| first == letter))
            {
                push_format(&mut result, format);
            }
        }
    }
    result
}

/// `snapshotImagePolicy` in `render/scene/image-policy.ts`.
pub fn snapshot_image_policy(policy: &ImagePolicy) -> ImagePolicy {
    ImagePolicy {
        override_level: policy.override_level,
        override_usages: policy.override_usages.clone(),
        formats: policy.formats.clone(),
    }
}

/// `imagePolicyFromControls` in `render/scene/image-policy.ts`.
pub fn image_policy_from_controls(
    override_level: i64,
    override_mask: i64,
    formats: &str,
) -> ImagePolicy {
    snapshot_image_policy(&ImagePolicy {
        override_level,
        override_usages: USAGE_BITS
            .iter()
            .filter(|(_, bit)| (override_mask & bit) != 0)
            .map(|(usage, _)| *usage)
            .collect(),
        formats: if formats.trim().to_lowercase() == "source" {
            None
        } else {
            Some(parse_image_formats(formats))
        },
    })
}

/// `DEFAULT_IMAGE_POLICY` in `render/scene/image-policy.ts`.
pub fn default_image_policy() -> ImagePolicy {
    image_policy_from_controls(1, -1, "png jpg tga jpeg bmp gif")
}

#[cfg(test)]
mod tests;
