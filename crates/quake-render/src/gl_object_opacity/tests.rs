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

use crate::gl::{GlCommand, GlDevice, RecordingGlDevice};
use crate::gl_object_opacity::GlObjectOpacity;

#[test]
fn opacity_pass_copies_binds_and_composites_in_order() {
    let mut device = RecordingGlDevice::new();
    let mut opacity = GlObjectOpacity::new(&mut device, PRECISION).expect("allocate");
    assert!(opacity.program_id() != 0);
    device.clear();
    opacity.copy_backdrops(&mut device, 640, 480).expect("copy");
    let blits: Vec<u32> = device
        .commands()
        .iter()
        .filter_map(|command| match command {
            GlCommand::BlitFramebuffer { mask, .. } => Some(*mask),
            _ => None,
        })
        .collect();
    assert_eq!(blits, vec![0x4000, 0x4500]);
    assert!(!opacity.is_active());
    opacity.begin_child(&mut device);
    assert!(opacity.is_active());
    assert!(opacity.bind(&mut device), "active bind");
    opacity.end_child();
    assert!(!opacity.is_active());
    opacity.composite(&mut device, 0.5, 640, 480, [0, 0, 640, 480], [0, 0, 640, 480], true);
    let commands = device.commands();
    let quad = commands
        .iter()
        .position(|command| matches!(command, GlCommand::Begin(7)))
        .expect("composite quad");
    let uniforms = commands
        .iter()
        .position(|command| matches!(
            command,
            GlCommand::Uniform1f { value: 0.5, .. }
        ))
        .expect("opacity uniform");
    assert!(uniforms < quad);
    opacity.destroy(&mut device);
    assert!(device.commands().iter().any(|command| matches!(
        command,
        GlCommand::DeleteFramebuffers(_)
    )));
}
