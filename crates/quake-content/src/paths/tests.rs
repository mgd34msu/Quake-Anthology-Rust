// SPDX-License-Identifier: GPL-2.0-or-later

use super::{model_image_path, normalize_resource_path};

mod paths_goldens;
use paths_goldens::OBS;

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let norm = |value: &str| -> String {
        match normalize_resource_path(value) {
            Ok(result) => result,
            Err(message) => format!("Error:RangeError:{message}"),
        }
    };
    let img = |value: &str| -> String {
        match model_image_path(value) {
            Ok(result) => result,
            Err(message) => format!("Error:RangeError:{message}"),
        }
    };
    got.push(norm("textures/a"));
    got.push(norm("textures/a b/c-d_e"));
    got.push(norm("textures\\a"));
    got.push(norm(""));
    got.push(norm("a/b/"));
    got.push(norm("/a"));
    got.push(norm("a/../b"));
    got.push(norm("../a"));
    got.push(norm("./a"));
    got.push(norm("c:/a"));
    got.push(norm("C:a"));
    got.push(norm("a//b"));
    got.push(norm("a\u{0}b"));
    got.push(img("textures/a.tga"));
    got.push(img("models/player/socket.tga"));
    got.push(img("a/b/../c"));
    got.push(img("a/./b"));
    got.push(img("../a"));
    got.push(img("a/../../b"));
    got.push(img("a\\b\\c"));
    got.push(img(""));
    got.push(img("a//b"));
    got.push(img("C:/a"));
    got.push(img("a/b/../../../c"));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
