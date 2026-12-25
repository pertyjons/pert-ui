use super::*;
use pert_ui_scene::{ExternalTextureId, SceneError};

#[test]
fn external_texture_metadata_accepts_filterable_2d_single_sampled_color_formats() {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
    for format in [
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureFormat::Rgb10a2Unorm,
        wgpu::TextureFormat::R8Unorm,
    ] {
        assert_eq!(
            validate_external_texture_metadata(wgpu::TextureDimension::D2, 1, format, usage),
            Ok(()),
            "{format:?} should be accepted"
        );
    }
}

#[test]
fn external_texture_metadata_rejects_invalid_dimension_samples_usage_and_formats() {
    let valid_usage = wgpu::TextureUsages::TEXTURE_BINDING;
    // Non-2D dimensions.
    for dim in [wgpu::TextureDimension::D1, wgpu::TextureDimension::D3] {
        assert!(matches!(
            validate_external_texture_metadata(
                dim,
                1,
                wgpu::TextureFormat::Rgba8UnormSrgb,
                valid_usage
            ),
            Err(RenderError::UnsupportedGraphics(_))
        ));
    }
    // Multisampled textures.
    assert!(matches!(
        validate_external_texture_metadata(
            wgpu::TextureDimension::D2,
            4,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            valid_usage
        ),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    // Missing TEXTURE_BINDING usage.
    assert!(matches!(
        validate_external_texture_metadata(
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT
        ),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    // Depth/stencil, integer, and unfilterable float formats.
    for rejected in [
        wgpu::TextureFormat::Depth24Plus,
        wgpu::TextureFormat::Depth24PlusStencil8,
        wgpu::TextureFormat::Depth32Float,
        wgpu::TextureFormat::Stencil8,
        wgpu::TextureFormat::Rgba8Uint,
        wgpu::TextureFormat::Rgba8Sint,
        wgpu::TextureFormat::R32Uint,
        wgpu::TextureFormat::Rgba32Float,
    ] {
        assert!(
            matches!(
                validate_external_texture_metadata(
                    wgpu::TextureDimension::D2,
                    1,
                    rejected,
                    valid_usage
                ),
                Err(RenderError::UnsupportedGraphics(_))
            ),
            "{rejected:?} should be rejected"
        );
    }
}

#[test]
fn preflight_rejects_missing_ids_and_target_aliasing() {
    let id1 = ExternalTextureId::from_raw(1).unwrap();
    let id2 = ExternalTextureId::from_raw(2).unwrap();
    let id3 = ExternalTextureId::from_raw(3).unwrap();

    let registered: [(ExternalTextureId, u32); 2] = [(id1, 100), (id2, 200)];
    let lookup = |id| registered.iter().find_map(|(k, v)| (*k == id).then_some(v));

    // All present and distinct from target (300) -> Ok.
    assert_eq!(
        preflight_lookup(&[id1, id2], lookup, Some(&300), |a, b| a == b),
        Ok(())
    );
    // Empty referenced list -> Ok even if target matches an unused entry.
    assert_eq!(
        preflight_lookup(&[], lookup, Some(&100), |a, b| a == b),
        Ok(())
    );
    // Missing id -> RenderError::Drawing(SceneError::UnresolvedExternalTexture).
    assert_eq!(
        preflight_lookup(&[id1, id3], lookup, Some(&300), |a, b| a == b),
        Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
            id3
        )))
    );
    // Target aliasing with a referenced external texture -> RenderError::Graphics.
    assert!(matches!(
        preflight_lookup(&[id1, id2], lookup, Some(&200), |a, b| a == b),
        Err(RenderError::Graphics(_))
    ));
}
