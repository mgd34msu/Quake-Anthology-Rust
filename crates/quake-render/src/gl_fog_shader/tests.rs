use crate::gl_fog_shader::*;

#[test]
fn uniforms_per_pass() {
    assert_eq!(
        fog_uniforms_for(FogPassKind::Sky),
        vec!["u_depth", "u_far_depth", "u_fog_color"]
    );
    assert_eq!(
        fog_uniforms_for(FogPassKind::Global),
        vec!["u_depth", "u_far_depth", "u_proj", "u_fog_color"]
    );
    assert_eq!(
        fog_uniforms_for(FogPassKind::Height),
        vec![
            "u_depth",
            "u_far_depth",
            "u_proj",
            "u_vieworg",
            "u_forward",
            "u_right",
            "u_up",
            "u_tan",
            "u_hf_start",
            "u_hf_end",
            "u_hf_density",
            "u_hf_falloff",
        ]
    );
    assert_eq!(FogPassKind::Global.value(), FOG_PASS_GLOBAL);
    assert_eq!(FogPassKind::Height.value(), FOG_PASS_HEIGHT);
    assert_eq!(FogPassKind::Sky.value(), FOG_PASS_SKY);
}

#[test]
fn vertex_sources_match() {
    assert_eq!(
        build_fog_vertex_shader_source(FogPassKind::Global),
        "#version 110\nvarying vec2 v_tc;\nvoid main() {\n  v_tc = gl_MultiTexCoord0.st;\n  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);\n}"
    );
    assert_eq!(
        build_fog_vertex_shader_source(FogPassKind::Height),
        "#version 110\nvarying vec2 v_tc;\nuniform vec3 u_forward;\nuniform vec3 u_right;\nuniform vec3 u_up;\nuniform vec4 u_tan;\nvarying vec3 v_ray;\nvoid main() {\n  v_tc = gl_MultiTexCoord0.st;\n  v_ray = u_forward + u_right * (gl_Vertex.x * u_tan.x) + u_up * (gl_Vertex.y * u_tan.y);\n  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);\n}"
    );
    assert_eq!(
        build_fog_vertex_shader_source(FogPassKind::Sky),
        build_fog_vertex_shader_source(FogPassKind::Global)
    );
}

#[test]
fn sky_fragment_source_matches() {
    assert_eq!(
        build_fog_fragment_shader_source(FogPassKind::Sky),
        "#version 110\nvarying vec2 v_tc;\nuniform sampler2D u_depth;\nuniform float u_far_depth;\nuniform vec4 u_fog_color;\nvoid main() {\n  float d = texture2D(u_depth, v_tc).r;\n  if (d < u_far_depth) discard;\n  gl_FragColor = vec4(u_fog_color.rgb, u_fog_color.a);\n}"
    );
}

#[test]
fn global_fragment_source_matches() {
    assert_eq!(
        build_fog_fragment_shader_source(FogPassKind::Global),
        "#version 110\nvarying vec2 v_tc;\nuniform sampler2D u_depth;\nuniform float u_far_depth;\nuniform vec4 u_proj;\nuniform vec4 u_fog_color;\nvoid main() {\n  float d = texture2D(u_depth, v_tc).r;\n  if (d >= u_far_depth) discard;\n  float ndc_z = 2.0 * d - 1.0;\n  float w = u_proj.y / (u_proj.x - ndc_z);\n  float frag_depth = d * w;\n  float dd = u_fog_color.a * frag_depth;\n  float fog = 1.0 - exp(-(dd * dd));\n  gl_FragColor = vec4(u_fog_color.rgb, fog);\n}"
    );
}

#[test]
fn height_fragment_source_matches() {
    assert_eq!(
        build_fog_fragment_shader_source(FogPassKind::Height),
        "#version 110\nvarying vec2 v_tc;\nuniform sampler2D u_depth;\nuniform float u_far_depth;\nuniform vec4 u_proj;\nvarying vec3 v_ray;\nuniform vec3 u_vieworg;\nuniform vec4 u_hf_start;\nuniform vec4 u_hf_end;\nuniform float u_hf_density;\nuniform float u_hf_falloff;\nvoid main() {\n  float d = texture2D(u_depth, v_tc).r;\n  if (d >= u_far_depth) discard;\n  float ndc_z = 2.0 * d - 1.0;\n  float w = u_proj.y / (u_proj.x - ndc_z);\n  float frag_depth = d * w;\n  vec3 v_world_pos = u_vieworg + v_ray * w;\n  float dir_z = normalize(v_world_pos - u_vieworg).z;\n  float s = sign(dir_z);\n  dir_z += 0.00001 * (1.0 - s * s);\n  float eye = u_vieworg.z - u_hf_start.w;\n  float pos = v_world_pos.z - u_hf_start.w;\n  float density = (exp(-u_hf_falloff * eye) - exp(-u_hf_falloff * pos)) / (u_hf_falloff * dir_z);\n  float extinction = 1.0 - clamp(exp(-density), 0.0, 1.0);\n  float fraction = clamp((pos - u_hf_start.w) / (u_hf_end.w - u_hf_start.w), 0.0, 1.0);\n  vec3 fog_color = mix(u_hf_start.rgb, u_hf_end.rgb, fraction) * extinction;\n  float fog = (1.0 - exp(-(u_hf_density * frag_depth))) * extinction;\n  gl_FragColor = vec4(fog_color, fog);\n}"
    );
}
