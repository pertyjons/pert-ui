//! Unit tests for the `wgpu` 30 backend (`pert_ui_wgpu::v30`), including
//! `naga` 30 WGSL shader parsing and validation, format/limit validation,
//! thread-safety traits, and shared root-type identity.

use crate::{
    backend30::imp::{
        pipelines::{validate_device_limits, validate_target_format},
        shapes, strokes,
    },
    v30::{
        EncodedFrame, ExternalTextureBinding, LimitError, RenderError, ResourceKind, SceneRenderer,
        SceneShared, TargetLoad, TargetSpec,
    },
};

#[test]
fn v30_types_implement_debug_clone_and_native_send_sync() {
    fn debug<T: std::fmt::Debug>() {}
    fn clone<T: Clone>() {}
    debug::<SceneShared>();
    debug::<SceneRenderer>();
    debug::<ExternalTextureBinding<'_>>();
    debug::<TargetSpec>();
    debug::<TargetLoad>();
    debug::<EncodedFrame>();
    debug::<RenderError>();
    debug::<LimitError>();
    debug::<ResourceKind>();
    clone::<SceneShared>();
    #[cfg(not(target_arch = "wasm32"))]
    {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<SceneShared>();
        send_sync::<SceneRenderer>();
        send_sync::<TargetSpec>();
        send_sync::<TargetLoad>();
        send_sync::<EncodedFrame>();
    }
}

#[cfg(feature = "wgpu31")]
#[test]
fn v30_reexports_share_backend_independent_type_identities_with_crate_root() {
    use std::any::TypeId;
    assert_eq!(
        TypeId::of::<TargetSpec>(),
        TypeId::of::<crate::TargetSpec>()
    );
    assert_eq!(
        TypeId::of::<TargetLoad>(),
        TypeId::of::<crate::TargetLoad>()
    );
    assert_eq!(
        TypeId::of::<EncodedFrame>(),
        TypeId::of::<crate::EncodedFrame>()
    );
    assert_eq!(
        TypeId::of::<RenderError>(),
        TypeId::of::<crate::RenderError>()
    );
    assert_eq!(
        TypeId::of::<LimitError>(),
        TypeId::of::<crate::LimitError>()
    );
    assert_eq!(
        TypeId::of::<ResourceKind>(),
        TypeId::of::<crate::ResourceKind>()
    );
    // `SceneShared` and `SceneRenderer` are distinct types per `wgpu` major version.
    assert_ne!(
        TypeId::of::<SceneShared>(),
        TypeId::of::<crate::SceneShared>()
    );
    assert_ne!(
        TypeId::of::<SceneRenderer>(),
        TypeId::of::<crate::SceneRenderer>()
    );
    assert_ne!(
        TypeId::of::<ExternalTextureBinding<'static>>(),
        TypeId::of::<crate::ExternalTextureBinding<'static>>()
    );
}

#[test]
fn v30_scene_shared_accepts_only_8bit_srgb_target_formats() {
    assert_eq!(
        validate_target_format(wgpu30::TextureFormat::Rgba8UnormSrgb),
        Ok(())
    );
    assert_eq!(
        validate_target_format(wgpu30::TextureFormat::Bgra8UnormSrgb),
        Ok(())
    );
    for unsupported in [
        wgpu30::TextureFormat::Rgba8Unorm,
        wgpu30::TextureFormat::Bgra8Unorm,
        wgpu30::TextureFormat::Rgba16Float,
        wgpu30::TextureFormat::Rgb10a2Unorm,
        wgpu30::TextureFormat::Depth24Plus,
        wgpu30::TextureFormat::R8Unorm,
    ] {
        assert!(
            matches!(
                validate_target_format(unsupported),
                Err(RenderError::UnsupportedGraphics(_))
            ),
            "{unsupported:?} should be rejected"
        );
    }
}

#[test]
fn v30_scene_shared_rejects_devices_below_minimum_limits() {
    assert_eq!(validate_device_limits(&wgpu30::Limits::default()), Ok(()));
    assert!(matches!(
        validate_device_limits(&wgpu30::Limits::downlevel_webgl2_defaults()),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    let checks: [fn(&mut wgpu30::Limits); 8] = [
        |l| l.max_texture_dimension_2d = strokes::PAGE_SIDE - 1,
        |l| l.max_bind_groups = 1,
        |l| l.max_bindings_per_bind_group = 2,
        |l| l.max_dynamic_uniform_buffers_per_pipeline_layout = 0,
        |l| l.max_storage_buffers_per_shader_stage = 2,
        |l| l.max_storage_buffer_binding_size = (shapes::RECORD_BYTES as u64) - 1,
        |l| l.max_inter_stage_shader_variables = 5,
        |l| l.max_color_attachment_bytes_per_sample = 7,
    ];
    for mutate in checks {
        let mut limits = wgpu30::Limits::default();
        mutate(&mut limits);
        assert!(matches!(
            validate_device_limits(&limits),
            Err(RenderError::UnsupportedGraphics(_))
        ));
    }
    let at_min_bytes = wgpu30::Limits {
        max_color_attachment_bytes_per_sample: 8,
        ..Default::default()
    };
    assert_eq!(validate_device_limits(&at_min_bytes), Ok(()));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn all_wgsl_shaders_parse_and_validate_under_naga_30() {
    use wgpu30::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };

    let shaders: [(&str, &str); 10] = [
        ("rectangles", include_str!("shaders/rectangles.wgsl")),
        ("masks", include_str!("shaders/masks.wgsl")),
        (
            "gradient_masks",
            concat!(
                include_str!("shaders/gradients.wgsl"),
                "\n",
                include_str!("shaders/gradient_masks.wgsl"),
            ),
        ),
        ("images", include_str!("shaders/images.wgsl")),
        (
            "layer_composite",
            concat!(
                include_str!("shaders/sdf.wgsl"),
                "\n",
                include_str!("shaders/layer_composite.wgsl"),
            ),
        ),
        (
            "shadows",
            concat!(
                include_str!("shaders/sdf.wgsl"),
                "\n",
                include_str!("shaders/shadows.wgsl"),
            ),
        ),
        ("shapes", shapes::SHADER_SOURCE),
        (
            "strokes",
            concat!(
                include_str!("shaders/sdf.wgsl"),
                "\n",
                include_str!("shaders/strokes.wgsl"),
            ),
        ),
        (
            "stroke_composite",
            include_str!("shaders/stroke_composite.wgsl"),
        ),
        (
            "gradient_stroke_composite",
            concat!(
                include_str!("shaders/gradients.wgsl"),
                "\n",
                include_str!("shaders/gradient_stroke_composite.wgsl"),
            ),
        ),
    ];

    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
    for (name, source) in shaders {
        let module = wgsl::parse_str(source)
            .unwrap_or_else(|err| panic!("naga 30 failed to parse WGSL shader `{name}`: {err}"));
        validator
            .validate(&module)
            .unwrap_or_else(|err| panic!("naga 30 failed to validate WGSL shader `{name}`: {err}"));
    }
}
