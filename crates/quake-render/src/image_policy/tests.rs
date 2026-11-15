// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the image-policy port.

use super::*;
#[path = "tests/image_policy_goldens.rs"]
mod image_policy_goldens;

fn policy_text(policy: &ImagePolicy) -> String {
    let formats = match &policy.formats {
        None => String::new(),
        Some(formats) => format!(
            ",\"formats\":[{}]",
            formats
                .iter()
                .map(|f| format!("\"{f}\""))
                .collect::<Vec<_>>()
                .join(",")
        ),
    };
    format!(
        "{{\"overrideLevel\":{},\"overrideUsages\":[{}]{}}}",
        policy.override_level,
        policy
            .override_usages
            .iter()
            .map(|u| format!("\"{u}\""))
            .collect::<Vec<_>>()
            .join(","),
        formats
    )
}

#[test]
fn image_policy_oracle() {
    let observed: Vec<(String, String)> = vec![
        (
            "fmt-all".into(),
            parse_image_formats("png jpg tga jpeg bmp gif").join(","),
        ),
        (
            "fmt-letters".into(),
            parse_image_formats("pjtbjg").join(","),
        ),
        (
            "fmt-mixed".into(),
            parse_image_formats("PNG jpg q3 t").join(","),
        ),
        (
            "fmt-empty".into(),
            format!("[{}]", parse_image_formats("").join(",")),
        ),
        (
            "fmt-dup".into(),
            parse_image_formats("jpg jpg png").join(","),
        ),
        ("fmt-junk".into(), parse_image_formats("xyz").join(",")),
        (
            "fmt-spaces".into(),
            parse_image_formats("  png   jpg  ").join(","),
        ),
        (
            "fmt-quoted".into(),
            parse_image_formats("\"png\" jpg").join(","),
        ),
        (
            "policy-mask".into(),
            policy_text(&image_policy_from_controls(2, 5, "png")),
        ),
        (
            "policy-source".into(),
            policy_text(&image_policy_from_controls(0, 0, "SOURCE")),
        ),
        (
            "policy-default".into(),
            policy_text(&default_image_policy()),
        ),
        (
            "policy-snap".into(),
            policy_text(&snapshot_image_policy(&default_image_policy())),
        ),
    ];
    assert_eq!(observed.len(), image_policy_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(image_policy_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
