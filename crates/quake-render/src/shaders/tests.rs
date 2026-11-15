// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the shader source port.

use super::*;
#[path = "tests/shader_goldens.rs"]
mod shader_goldens;

#[test]
fn shaders_match_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    got.push(("fog-uniforms-global".into(), fog_uniforms_for(0).join(",")));
    got.push(("fog-uniforms-height".into(), fog_uniforms_for(1).join(",")));
    got.push(("fog-uniforms-sky".into(), fog_uniforms_for(2).join(",")));
    got.push(("fog-uniforms-bad".into(), fog_uniforms_for(3).join(",")));
    got.push((
        "fog-vertex-global".into(),
        build_fog_vertex_shader_source(0),
    ));
    got.push((
        "fog-vertex-height".into(),
        build_fog_vertex_shader_source(1),
    ));
    got.push(("fog-vertex-sky".into(), build_fog_vertex_shader_source(2)));
    got.push((
        "fog-fragment-global".into(),
        build_fog_fragment_shader_source(0),
    ));
    got.push((
        "fog-fragment-height".into(),
        build_fog_fragment_shader_source(1),
    ));
    got.push((
        "fog-fragment-sky".into(),
        build_fog_fragment_shader_source(2),
    ));
    got.push((
        "fog-fragment-bad".into(),
        build_fog_fragment_shader_source(7),
    ));
    got.push(("shadow-world".into(), shadow_factor_lines(false).join("\n")));
    got.push(("shadow-model".into(), shadow_factor_lines(true).join("\n")));
    got.push((
        "shadow-count".into(),
        format!(
            "{}/{}",
            shadow_factor_lines(false).len(),
            shadow_factor_lines(true).len()
        ),
    ));

    let want: Vec<(String, String)> = shader_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
