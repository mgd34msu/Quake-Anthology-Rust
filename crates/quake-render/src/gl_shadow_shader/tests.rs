use crate::gl_shadow_shader::{shadow_factor_lines, ShadowReceiver};

#[test]
fn line_counts_and_biases_match_oracle() {
    let world = shadow_factor_lines(ShadowReceiver::World);
    let model = shadow_factor_lines(ShadowReceiver::Model);
    assert_eq!(world.len(), 64);
    assert_eq!(model.len(), 64);
    assert_eq!(
        world.iter().find(|l| l.contains("lproj.z -")).unwrap(),
        "                lit += (lproj.z - 0.0005) > d ? 0.0 : 1.0;"
    );
    assert_eq!(
        model.iter().find(|l| l.contains("lproj.z -")).unwrap(),
        "                lit += (lproj.z - 0.0025) > d ? 0.0 : 1.0;"
    );
    assert_eq!(
        world.iter().find(|l| l.contains("float bias")).unwrap(),
        "          float bias = 1.0 + axial * (2.0 / face_texels) * 2.0;"
    );
    assert_eq!(
        model.iter().find(|l| l.contains("float bias")).unwrap(),
        "          float bias = 5.0 + axial * (2.0 / face_texels) * 6.0;"
    );
    assert_ne!(world, model);
    let differ = world.iter().zip(&model).filter(|(w, m)| w != m).count();
    // bias line + cube bias line differ only.
    assert_eq!(differ, 2);
}
