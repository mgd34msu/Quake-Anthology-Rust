use crate::gl_object_opacity::*;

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
        "#version 120\nvarying vec2 tc;\nvoid main() { tc = gl_Vertex.xy * 0.5 + 0.5; gl_Position = gl_Vertex; }\n"
    );
    assert_eq!(
        FRAGMENT_SHADER,
        "#version 120\nuniform sampler2D backdrop;\nuniform sampler2D result;\nuniform float opacity;\nvarying vec2 tc;\nvoid main() {\n  vec4 b = texture2D(backdrop, tc);\n  gl_FragColor = b + opacity * (texture2D(result, tc) - b);\n}\n"
    );
}

#[test]
fn format_decisions() {
    assert_eq!(color_internal_format(PRECISION), 0x8058);
    assert_eq!(
        color_internal_format(Precision {
            alpha_bits: 0,
            ..PRECISION
        }),
        0x8d62
    );
    assert_eq!(
        color_internal_format(Precision {
            color_bits: 24,
            alpha_bits: 0,
            ..PRECISION
        }),
        0x8051
    );
    assert_eq!(depth_internal(PRECISION, false), 0x88f0);
    assert_eq!(depth_internal(PRECISION, true), 0x8cad);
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
    assert_eq!(depth_format(PRECISION), 0x84f9);
    assert_eq!(depth_type(PRECISION, true), 0x8dad);
    assert_eq!(stencil_attachment(PRECISION), 0x821a);
    assert_eq!(blit_mask(PRECISION, 0), 0x4000);
    assert_eq!(blit_mask(PRECISION, 1), 0x4500);
}
