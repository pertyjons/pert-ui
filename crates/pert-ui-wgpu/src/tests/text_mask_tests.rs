use pert_ui_runtime::{Color, MaskBlend};

#[test]
fn text_mask_shader_matches_runtime_contrast_constant() {
    // Verify both solid and gradient text shaders carry the same contrast
    // constant as `MaskBlend::Text::contrast_factor` (for pure black,
    // l = 0 -> k = 0.45).
    let expected_k = MaskBlend::Text.contrast_factor(Color::from_srgb8(0, 0, 0, 255));
    let expected_literal = format!("{expected_k:.2}");
    let expected_expr = format!("let k = {expected_literal} * (1.0 - 2.0 * l);");
    for (name, shader) in [
        (
            "../shaders/masks.wgsl",
            include_str!("../shaders/masks.wgsl"),
        ),
        (
            "../shaders/gradient_masks.wgsl",
            include_str!("../shaders/gradient_masks.wgsl"),
        ),
    ] {
        assert!(
            shader.contains(&expected_expr),
            "{name} contrast constant drifted from MaskBlend::Text ({expected_k})"
        );
    }
}
