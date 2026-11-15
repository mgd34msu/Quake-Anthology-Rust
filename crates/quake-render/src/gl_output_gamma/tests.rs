use crate::gl_object_opacity::Precision;
use crate::gl_output_gamma::*;

const PRECISION: Precision = Precision {
    depth_bits: 24,
    stencil_bits: 8,
    color_bits: 16,
    alpha_bits: 8,
};

#[test]
fn shaders_match_source() {
    assert_eq!(
        VERTEX_SHADER,
        "#version 120\nvarying vec2 tc;\nvoid main() { tc = gl_MultiTexCoord0.xy; gl_Position = gl_Vertex; }\n"
    );
    assert_eq!(
        FRAGMENT_SHADER,
        "#version 120\nuniform sampler2D rawColor;\nuniform sampler2D gammaTable;\nvarying vec2 tc;\nfloat corrected(float value) {\n  return texture2D(gammaTable, vec2((floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5) + 0.5) / 256.0, 0.5)).r;\n}\nvoid main() {\n  vec4 color = texture2D(rawColor, tc);\n  gl_FragColor = vec4(corrected(color.r), corrected(color.g), corrected(color.b), color.a);\n}\n"
    );
}

#[test]
fn format_decisions() {
    assert_eq!(depth_internal(PRECISION, false), 0x88f0);
    assert_eq!(depth_type(PRECISION, true), 0x8dad);
    assert_eq!(depth_format(PRECISION), 0x84f9);
    assert_eq!(blit_mask(PRECISION), 0x4500);
    assert_eq!(color_internal(PRECISION), 0x8058);
    assert_eq!(stencil_attachment(PRECISION), 0x821a);
    assert_eq!(
        depth_internal(
            Precision {
                stencil_bits: 0,
                ..PRECISION
            },
            false
        ),
        0x81a6
    );
}
