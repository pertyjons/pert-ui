use super::*;

#[test]
fn premultiplication_happens_in_linear_light() {
    // Straight sRGB 255 at half coverage is linear 0.5, which encodes to 188,
    // not the 128 that premultiplying the encoded byte would give.
    let image = RasterImage::from_srgba8(1, 1, vec![255, 255, 255, 128]).unwrap();
    let expected = (1.055 * (128.0f32 / 255.0).powf(1.0 / 2.4) - 0.055) * 255.0;
    assert!((f32::from(image.pixels()[0]) - expected).abs() <= 1.0);
    assert_eq!(image.pixels()[3], 128);
    let clear = RasterImage::from_srgba8(1, 1, vec![9, 9, 9, 0]).unwrap();
    assert_eq!(clear.pixels(), &[0, 0, 0, 0]);
}

#[test]
fn arena_deduplicates_equal_content_across_allocations() {
    let a = RasterImage::from_srgba8(1, 1, vec![1, 2, 3, 255]).unwrap();
    let b = RasterImage::from_srgba8(1, 1, vec![1, 2, 3, 255]).unwrap();
    let c = RasterImage::from_srgba8(1, 1, vec![3, 2, 1, 255]).unwrap();
    assert!(!Arc::ptr_eq(&a.pixels, &b.pixels));
    let mut arena = Arena::default();
    assert_eq!(arena.intern(&a), 0);
    assert_eq!(arena.intern(&b), 0);
    assert_eq!(arena.intern(&c), 1);
    assert_eq!(arena.items().len(), 2);
}

#[test]
fn a_key_collision_never_merges_different_content() {
    let a = RasterImage::from_srgba8(1, 1, vec![1, 2, 3, 255]).unwrap();
    let mut b = RasterImage::from_srgba8(1, 1, vec![4, 5, 6, 255]).unwrap();
    b.key = a.key;
    let mut arena = Arena::default();
    assert_eq!(arena.intern(&a), 0);
    assert_eq!(arena.intern(&b), 1);
}

#[test]
fn construction_rejects_inconsistent_or_oversized_data() {
    assert!(RasterImage::from_srgba8(0, 1, vec![]).is_err());
    assert!(RasterImage::from_srgba8(1, 1, vec![0; 3]).is_err());
    assert!(RasterImage::from_srgba8(4097, 4096, Vec::new()).is_err());
    assert_eq!(RasterImage::MAX_BYTES, 64 * 1024 * 1024);
}

#[test]
fn external_texture_id_validates_nonzero_and_preserves_ordering() {
    assert_eq!(ExternalTextureId::from_raw(0), None);
    let one = ExternalTextureId::new(NonZeroU64::MIN);
    let seven = ExternalTextureId::from_raw(7).unwrap();
    assert_eq!(one.get(), NonZeroU64::MIN);
    assert_eq!(one.raw(), 1);
    assert_eq!(u64::from(seven), 7);
    assert_eq!(NonZeroU64::from(seven).get(), 7);
    assert_eq!(ExternalTextureId::from(NonZeroU64::new(7).unwrap()), seven);
    assert!(one < seven);
    assert_eq!(
        ExternalTextureAlpha::default(),
        ExternalTextureAlpha::Premultiplied
    );
}

#[cfg(feature = "serde")]
#[test]
fn external_texture_id_serde_roundtrip_and_rejects_zero() {
    let id = ExternalTextureId::from_raw(42).unwrap();
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, "42");
    let decoded: ExternalTextureId = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, id);
    assert!(serde_json::from_str::<ExternalTextureId>("0").is_err());
}
