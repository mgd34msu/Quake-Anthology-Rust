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

use crate::gl::{GlCommand, GlDevice, RecordingGlDevice};
use crate::gl_output_gamma::GlOutputGamma;

#[test]
fn gamma_allocates_binds_finishes_and_closes() {
    let mut device = RecordingGlDevice::new();
    let mut gamma = GlOutputGamma::new(&mut device, PRECISION, &vec![0u8; 256]).expect("gamma");
    device.clear();
    // First bind allocates color storage and copies in the window content.
    let changed = gamma.bind(&mut device, 0x405, 320, 240).expect("bind");
    assert!(changed);
    let commands = device.commands();
    assert!(commands.iter().any(|command| matches!(
        command,
        GlCommand::TexImage2d { width: 320, height: 240, .. }
    )));
    let blit = commands
        .iter()
        .position(|command| matches!(command, GlCommand::BlitFramebuffer { .. }))
        .expect("initial blit");
    let rebind = commands
        .iter()
        .position(|command| matches!(
            command,
            GlCommand::BindFramebuffer { framebuffer, .. } if *framebuffer != 0
        ))
        .expect("target bind");
    assert!(rebind < blit, "target binds before its first copy");
    // Rebinding the same buffer/size does not allocate again.
    device.clear();
    let changed = gamma.bind(&mut device, 0x405, 320, 240).expect("rebind");
    assert!(!changed);
    assert!(!device.commands().iter().any(|command| matches!(
        command,
        GlCommand::TexImage2d { .. }
    )));
    gamma.finish(&mut device, 0x405);
    let commands = device.commands();
    assert!(commands.iter().any(|command| matches!(command, GlCommand::Begin(7))));
    gamma.restore(&mut device, 0x405);
    gamma.close(&mut device);
    assert!(device.commands().iter().any(|command| matches!(
        command,
        GlCommand::DeleteFramebuffers(_)
    )));
}
