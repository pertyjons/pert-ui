use super::*;
fn scene(color: Color, size: f32) -> DisplayList {
    let path = Path::polygon([
        Point::new(0.0, 0.0).unwrap(),
        Point::new(size, 0.0).unwrap(),
        Point::new(size, size).unwrap(),
        Point::new(0.0, size).unwrap(),
    ])
    .unwrap();
    let mut scene = DisplayList {
        viewport: Viewport::new(size, size, 1.0).unwrap(),
        ..Default::default()
    };
    let id = VectorId(scene.vectors.intern(&VectorGeometry::new(
        path,
        VectorStyle::Fill(FillRule::NonZero),
    )));
    scene.commands.push(DrawCommand::DrawVector {
        vector: id,
        origin: Point::default(),
        scale: 1.0,
        paint: Paint::Solid(color),
        clip: None,
    });
    scene
}
#[test]
fn preparing_fills_leaves_strokes_and_masks_fills() -> Result<(), Box<dyn std::error::Error>> {
    let style = StrokeStyle::new(Length::new(2.0)?);
    let line = Path::polyline([Point::new(2.0, 2.0)?, Point::new(14.0, 9.0)?])?;
    let curve = PathBuilder::new()
        .move_to(Point::new(2.0, 2.0)?)
        .quad_to(Point::new(8.0, 14.0)?, Point::new(14.0, 2.0)?)
        .build()?;
    let mut scene = DisplayList {
        viewport: Viewport::new(16.0, 16.0, 1.0)?,
        ..Default::default()
    };
    let clip = Some(Rect::new(1.0, 1.0, 12.0, 12.0)?);
    for (path, style) in [
        (curve.clone(), VectorStyle::Fill(FillRule::NonZero)),
        (line.clone(), VectorStyle::Stroke(style)),
        (curve, VectorStyle::Stroke(style)),
        (line, VectorStyle::Stroke(style)),
    ] {
        let id = VectorId(scene.vectors.intern(&VectorGeometry::new(path, style)));
        scene.commands.push(DrawCommand::DrawVector {
            vector: id,
            origin: Point::new(1.0, 0.5)?,
            scale: 1.5,
            paint: Paint::Solid(Color::WHITE),
            clip,
        });
    }
    let prepared = VectorRasterizer::default().prepare_fills(&scene)?;
    let kept: Vec<bool> = prepared
        .commands()
        .iter()
        .map(|command| matches!(command, DrawCommand::DrawVector { .. }))
        .collect();
    // The fill becomes a mask; the strokes stay, curved or not.
    assert_eq!(kept, [false, true, true, true]);
    assert!(matches!(
        prepared.commands()[0],
        DrawCommand::DrawMask { .. }
    ));
    // The kept strokes keep their placement, and equal ones share a
    // vector.
    assert_eq!(prepared.vectors().len(), 2);
    assert_eq!(prepared.commands()[1], prepared.commands()[3]);
    for command in prepared.commands()[1..].iter().copied() {
        let DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            paint,
            clip: kept_clip,
        } = command
        else {
            unreachable!("checked above");
        };
        assert!(crate::PreparedStroke::accepts(
            prepared.vector(vector).ok_or("the kept vector")?
        ));
        assert_eq!(
            (origin, scale, paint, kept_clip),
            (Point::new(1.0, 0.5)?, 1.5, Paint::Solid(Color::WHITE), clip)
        );
    }
    // `prepare` lowers every vector.
    let lowered = scene.rasterized()?;
    assert!(lowered.vectors().is_empty());
    assert!(
        lowered
            .commands()
            .iter()
            .all(|command| matches!(command, DrawCommand::DrawMask { .. }))
    );
    // A stroke with a non-finite scale is the renderer's to refuse.
    let Some(DrawCommand::DrawVector { scale, .. }) = scene.commands.get_mut(2) else {
        unreachable!("recorded above");
    };
    *scale = f32::NAN;
    assert!(VectorRasterizer::default().prepare_fills(&scene).is_ok());
    assert!(VectorRasterizer::default().prepare(&scene).is_err());
    Ok(())
}

#[test]
fn a_reference_missing_from_its_scene_names_the_id() {
    let mut cache = VectorRasterizer::default();
    let mut foreign = scene(Color::WHITE, 16.0);
    foreign.vectors = Default::default();
    assert_eq!(
        cache.prepare(&foreign),
        Err(SceneError::MissingVector(VectorId(0)))
    );
    let mut masked = DisplayList {
        viewport: Viewport::new(16.0, 16.0, 1.0).unwrap(),
        ..Default::default()
    };
    masked.commands.push(DrawCommand::DrawMask {
        rect: Rect::new(0.0, 0.0, 4.0, 4.0).unwrap(),
        mask: MaskId(3),
        paint: Paint::Solid(Color::WHITE),
        turn: crate::QuarterTurn::None,
        blend: crate::MaskBlend::Linear,
        clip: None,
    });
    assert_eq!(
        cache.prepare(&masked),
        Err(SceneError::MissingMask(MaskId(3)))
    );
    // The message names the missing ID's index.
    assert_eq!(
        SceneError::MissingVector(VectorId(0)).to_string(),
        "a command refers to vector 0 missing from its scene"
    );
    assert_eq!(
        SceneError::MissingMask(MaskId(3)).to_string(),
        "a command refers to mask 3 missing from its scene"
    );
    assert_eq!(
        SceneError::MissingImage(crate::ImageId(7)).to_string(),
        "a command refers to image 7 missing from its scene"
    );
}
#[test]
fn persistent_fallback_reuses_tinted_coverage_recovers_and_evicts() {
    let mut cache = VectorRasterizer::default();
    let first = cache.prepare(&scene(Color::WHITE, 16.0)).unwrap();
    let pixels = first.masks()[0].pixels().as_ptr();
    let tinted = cache.prepare(&scene(Color::ACCENT, 16.0)).unwrap();
    assert_eq!(
        pixels,
        tinted.masks()[0].pixels().as_ptr(),
        "same immutable coverage allocation"
    );
    assert_eq!(
        cache.prepare(&scene(Color::WHITE, 5000.0)),
        Err(SceneError::CoverageTooLarge)
    );
    let recovered = cache.prepare(&scene(Color::WHITE, 16.0)).unwrap();
    assert_eq!(first, recovered);
    assert_eq!(pixels, recovered.masks()[0].pixels().as_ptr());
    cache.prepare(&DisplayList::default()).unwrap();
    assert!(
        cache.cache.is_empty(),
        "empty scenes evict obsolete coverage"
    );
}
/// The shared popup shadow with a blur radius of `blur`.
fn popup(blur: f32) -> crate::Shadow {
    crate::Shadow::POPUP.scaled(blur / 12.0).unwrap()
}
/// A scene of one shadow cast by an 8 × 8 mask of `pixels`.
fn shadowed(blur: f32, color: Color, pixels: Vec<u8>) -> DisplayList {
    let mut scene = DisplayList {
        viewport: Viewport::new(64.0, 64.0, 1.0).unwrap(),
        ..Default::default()
    };
    let mask = MaskId(scene.masks.intern(&MaskImage::new(8, 8, pixels).unwrap()));
    scene.commands.push(DrawCommand::DrawShadow {
        caster: crate::ShadowCaster::Mask {
            rect: Rect::new(20.0, 20.0, 8.0, 8.0).unwrap(),
            mask,
            turn: crate::QuarterTurn::None,
        },
        shadow: popup(blur),
        color,
        clip: None,
    });
    scene
}
#[test]
fn invisible_mask_shadows_are_dropped_before_derivation() {
    let mut cache = VectorRasterizer::default();
    for blur in [0.0, 6.0] {
        let mut scene = shadowed(blur, Color::WHITE, vec![255; 64]);
        // Moved wholly past the window's right edge, by its offset and
        // further than its blur reaches.
        if let DrawCommand::DrawShadow { shadow, .. } = &mut scene.commands[0] {
            *shadow = shadow.with_offset(Point::new(45.0 + 4.0 * blur, 0.0).unwrap());
        }
        let lowered = cache.prepare(&scene).unwrap();
        assert!(lowered.commands.is_empty(), "blur {blur}");
        assert!(lowered.masks().is_empty(), "blur {blur}");
        assert!(cache.shadows.is_empty(), "blur {blur}: nothing derived");
    }
}
#[test]
fn an_oversized_vector_shadow_is_refused_before_it_is_covered() {
    let mut cache = VectorRasterizer::default();
    for style in [VectorStyle::Fill(FillRule::NonZero), outline()] {
        for spread in [2.0e38_f32, 1.0e8] {
            let wide = popup(0.0).with_spread(spread).unwrap();
            let scene = vector_shadowed(style, wide, 1.0, None);
            assert_eq!(
                cache.prepare(&scene),
                Err(SceneError::CoverageTooLarge),
                "{style:?} {spread}"
            );
        }
    }
}
/// A scene of one shadow cast by a 16-unit square at (20, 20), filled or
/// stroked as `style`.
fn vector_shadowed(
    style: VectorStyle,
    shadow: crate::Shadow,
    scale: f32,
    clip: Option<Rect>,
) -> DisplayList {
    let path = crate::Path::polygon([
        Point::new(0.0, 0.0).unwrap(),
        Point::new(16.0, 0.0).unwrap(),
        Point::new(16.0, 16.0).unwrap(),
        Point::new(0.0, 16.0).unwrap(),
    ])
    .unwrap();
    let mut scene = DisplayList {
        viewport: Viewport::new(64.0, 64.0, 1.0).unwrap(),
        ..Default::default()
    };
    let vector = VectorId(scene.vectors.intern(&VectorGeometry::new(path, style)));
    scene.commands.push(DrawCommand::DrawShadow {
        caster: crate::ShadowCaster::Vector {
            vector,
            origin: Point::new(20.0, 20.0).unwrap(),
            scale,
        },
        shadow,
        color: Color::WHITE,
        clip,
    });
    scene
}
fn outline() -> VectorStyle {
    VectorStyle::Stroke(crate::StrokeStyle::new(crate::Length::new(2.0).unwrap()))
}
#[test]
fn vector_shadows_check_their_reference_and_scale_before_skipping() {
    let mut cache = VectorRasterizer::default();
    // Wholly clipped, which would otherwise skip the shadow.
    let hidden = Some(Rect::new(0.0, 0.0, 0.0, 0.0).unwrap());
    for style in [VectorStyle::Fill(FillRule::NonZero), outline()] {
        let mut missing = vector_shadowed(style, popup(6.0), 1.0, hidden);
        if let DrawCommand::DrawShadow {
            caster: crate::ShadowCaster::Vector { vector, .. },
            ..
        } = &mut missing.commands[0]
        {
            *vector = VectorId(9);
        }
        assert_eq!(
            cache.prepare(&missing),
            Err(SceneError::MissingVector(VectorId(9)))
        );
        for (scale, error) in [
            (f32::NAN, crate::GeometryError::NonFinite),
            (0.0, crate::GeometryError::NonPositiveScale),
            (-1.0, crate::GeometryError::NonPositiveScale),
        ] {
            let scene = vector_shadowed(style, popup(6.0), scale, hidden);
            assert_eq!(cache.prepare(&scene), Err(error.into()), "{scale}");
            assert_eq!(cache.prepare_fills(&scene), Err(error.into()), "{scale}");
        }
    }
}
#[test]
fn unblurred_stroke_shadows_stay_vectors_for_stroke_renderers() {
    let hard = popup(0.0).with_offset(Point::new(3.0, 2.0).unwrap());
    let mut scene = vector_shadowed(outline(), hard, 1.0, None);
    scene.commands.push(DrawCommand::DrawShadow {
        caster: crate::ShadowCaster::Shape {
            rect: Rect::new(4.0, 4.0, 8.0, 8.0).unwrap(),
            shape: crate::Shape::RECTANGLE,
        },
        shadow: popup(6.0),
        color: Color::WHITE,
        clip: None,
    });
    let kept = VectorRasterizer::default().prepare_fills(&scene).unwrap();
    assert!(
        matches!(
            kept.commands.as_slice(),
            [
                DrawCommand::DrawVector { origin, .. },
                DrawCommand::DrawShadow {
                    caster: crate::ShadowCaster::Shape { .. },
                    ..
                },
            ] if *origin == Point::new(23.0, 22.0).unwrap()
        ),
        "{:?}",
        kept.commands
    );
    let covered = VectorRasterizer::default().prepare(&scene).unwrap();
    assert!(matches!(
        covered.commands.as_slice(),
        [
            DrawCommand::DrawMask { .. },
            DrawCommand::DrawShadow {
                caster: crate::ShadowCaster::Shape { .. },
                ..
            },
        ]
    ));
}
#[test]
fn derived_vector_shadows_are_reused_across_frames() {
    let mut cache = VectorRasterizer::default();
    for style in [VectorStyle::Fill(FillRule::NonZero), outline()] {
        let scene = vector_shadowed(style, popup(6.0), 1.0, None);
        let first = cache.prepare(&scene).unwrap();
        let again = cache.prepare(&scene).unwrap();
        assert_eq!(
            first.masks()[0].pixels().as_ptr(),
            again.masks()[0].pixels().as_ptr(),
            "{style:?}"
        );
    }
}
#[test]
fn only_unblurred_mask_shadows_snap_to_whole_pixels() {
    for (blur, snapped) in [(0.0, true), (6.0, false)] {
        let mut scene = shadowed(blur, Color::WHITE, vec![255; 64]);
        if let DrawCommand::DrawShadow { shadow, .. } = &mut scene.commands[0] {
            *shadow = popup(blur).with_offset(Point::new(0.4, 0.6).unwrap());
        }
        let lowered = VectorRasterizer::default().prepare(&scene).unwrap();
        let DrawCommand::DrawMask { rect, .. } = lowered.commands[0] else {
            panic!("a mask: {:?}", lowered.commands);
        };
        if snapped {
            assert_eq!((rect.x(), rect.y()), (20.0, 21.0));
        } else {
            assert!(
                rect.x().fract() != 0.0 && rect.y().fract() != 0.0,
                "{rect:?}"
            );
        }
    }
}
#[test]
fn derived_shadows_are_reused_by_source_and_parameters_not_tint() {
    let square = vec![255; 64];
    let mut cache = VectorRasterizer::default();
    let first = cache
        .prepare(&shadowed(6.0, Color::WHITE, square.clone()))
        .unwrap();
    let derived = first.masks()[0].pixels().as_ptr();
    let tinted = cache
        .prepare(&shadowed(6.0, Color::ACCENT, square.clone()))
        .unwrap();
    assert_eq!(
        derived,
        tinted.masks()[0].pixels().as_ptr(),
        "a new tint reuses it"
    );
    let blurred = cache
        .prepare(&shadowed(8.0, Color::WHITE, square.clone()))
        .unwrap();
    assert_ne!(
        derived,
        blurred.masks()[0].pixels().as_ptr(),
        "a new blur derives anew"
    );
    let mut other = square.clone();
    other[0] = 0;
    let changed = cache.prepare(&shadowed(6.0, Color::WHITE, other)).unwrap();
    assert_ne!(
        changed.masks()[0],
        first.masks()[0],
        "a new source derives anew"
    );
    // A failed preparation keeps what the last successful one used.
    let again = cache
        .prepare(&shadowed(6.0, Color::WHITE, square.clone()))
        .unwrap();
    let kept = again.masks()[0].pixels().as_ptr();
    let mut failing = shadowed(6.0, Color::WHITE, square.clone());
    failing.commands.push(DrawCommand::DrawShadow {
        caster: crate::ShadowCaster::Mask {
            rect: Rect::new(0.0, 0.0, 8.0, 8.0).unwrap(),
            mask: MaskId(7),
            turn: crate::QuarterTurn::None,
        },
        shadow: popup(6.0),
        color: Color::WHITE,
        clip: None,
    });
    assert_eq!(
        cache.prepare(&failing),
        Err(SceneError::MissingMask(MaskId(7)))
    );
    let after = cache.prepare(&shadowed(6.0, Color::WHITE, square)).unwrap();
    assert_eq!(kept, after.masks()[0].pixels().as_ptr());
    cache.prepare(&DisplayList::default()).unwrap();
    assert!(
        cache.shadows.is_empty(),
        "empty scenes evict derived shadows"
    );
}
#[test]
fn resizing_around_wholly_visible_geometry_reuses_coverage() {
    let mut cache = VectorRasterizer::default();
    let mut first = scene(Color::WHITE, 16.0);
    first.viewport = Viewport::new(32.0, 32.0, 1.0).unwrap();
    let first = cache.prepare(&first).unwrap();
    let mut wider = scene(Color::WHITE, 16.0);
    wider.viewport = Viewport::new(64.0, 48.0, 1.0).unwrap();
    let resized = cache.prepare(&wider).unwrap();
    assert_eq!(
        first.masks()[0].pixels().as_ptr(),
        resized.masks()[0].pixels().as_ptr(),
        "a clip change outside the geometry keeps its coverage"
    );
    let mut cropped = scene(Color::WHITE, 16.0);
    cropped.viewport = Viewport::new(8.0, 16.0, 1.0).unwrap();
    let cropped = cache.prepare(&cropped).unwrap();
    assert_eq!(
        cropped.masks()[0].width(),
        8,
        "a crop still rasterizes anew"
    );
}
#[test]
fn coverage_bounds_crop_matches_the_plain_clip() {
    let points = [(0.0, 0.0), (20.0, 2.0), (4.0, 12.0), (18.0, 18.0)]
        .map(|(x, y)| Point::new(x, y).unwrap());
    let path = PathBuilder::new()
        .move_to(points[0])
        .line_to(points[1])
        .line_to(points[2])
        .cubic_to(points[3], points[0], points[1])
        .build()
        .unwrap();
    let rules = [FillRule::EvenOdd, FillRule::NonZero];
    let clips = [
        Rect::new(-100.0, -100.0, 400.0, 400.0).unwrap(),
        Rect::new(-50.0, 3.0, 400.0, 7.5).unwrap(),
        Rect::new(5.25, -50.0, 3.5, 400.0).unwrap(),
        Rect::new(30.0, 30.0, 10.0, 10.0).unwrap(),
    ];
    for rule in rules {
        for scale in [1.0, 1.5, 2.0] {
            for phase in [(0.0, 0.0), (0.3, 0.75), (0.999, 0.001)] {
                let fill = |clip| {
                    crate::path::rasterize_fill(&path, rule, scale, clip, phase)
                        .unwrap()
                        .map(|(mask, rect, _)| (mask, rect))
                };
                let bounds = crate::path::coverage_bounds(&path, scale).unwrap();
                let whole = fill(None);
                assert_eq!(fill(Some(bounds)), whole, "the bounds contain all coverage");
                for clip in clips {
                    assert_eq!(fill(Some(clip.intersection(bounds))), fill(Some(clip)));
                }
            }
        }
    }
}
/// A ten-unit square filled at `origin` under the view scale `view`.
fn square(viewport: Viewport, origin: (f32, f32), view: f32) -> DisplayList {
    let mut scene = scene(Color::WHITE, 10.0);
    scene.viewport = viewport;
    let DrawCommand::DrawVector {
        origin: o, scale, ..
    } = &mut scene.commands[0]
    else {
        unreachable!()
    };
    *o = p(origin.0, origin.1);
    *scale = view;
    scene
}
/// The one mask of a prepared scene with its rectangle in frame pixels.
fn placed(prepared: &DisplayList) -> (&MaskImage, [f64; 4]) {
    let [DrawCommand::DrawMask { mask, rect, .. }] = prepared.commands() else {
        panic!("one mask expected");
    };
    let scale = prepared.viewport().scale();
    (
        prepared.mask(*mask).unwrap(),
        rect.values().map(|v| f64::from(v) * scale),
    )
}
#[test]
fn a_fill_is_rasterized_on_the_frames_pixels_at_any_position() {
    for scale in [1.0, 1.25, 2.0] {
        for origin in [(3.3, 4.7), (0.0, 0.0), (17.999, 0.001), (-2.6, 5.5)] {
            let viewport = Viewport::new(64.0, 48.0, scale).unwrap();
            let prepared = VectorRasterizer::default()
                .prepare(&square(viewport, origin, 1.0))
                .unwrap();
            let (mask, rect) = placed(&prepared);
            let name = format!("{scale} {origin:?}");
            // The rectangle lies on whole pixels, one texel each, within
            // what its `f32` logical coordinates hold.
            for edge in [rect[0], rect[1]] {
                assert!((edge - edge.round()).abs() < 1e-4, "{name}: {rect:?}");
            }
            assert!((rect[2] - f64::from(mask.width())).abs() < 1e-4, "{name}");
            assert!((rect[3] - f64::from(mask.height())).abs() < 1e-4, "{name}");
            // Each texel holds the area of the square inside its pixel:
            // exactly across, and to the four sub-scanlines of a row down.
            let (left, top) = (rect[0].round(), rect[1].round());
            let low = |v: f32| (f64::from(v).max(0.0)) * scale;
            let high = |v: f32, limit: f32| f64::from(v + 10.0).min(f64::from(limit)) * scale;
            let (x0, x1) = (low(origin.0), high(origin.0, 64.0));
            let (y0, y1) = (low(origin.1), high(origin.1, 48.0));
            let overlap =
                |a: f64, b: f64, cell: f64| (b.min(cell + 1.0) - a.max(cell)).clamp(0.0, 1.0);
            for row in 0..mask.height() {
                for column in 0..mask.width() {
                    let across = overlap(x0, x1, left + f64::from(column));
                    let wanted = across * overlap(y0, y1, top + f64::from(row));
                    let got = f64::from(mask.pixels()[(row * mask.width() + column) as usize]);
                    assert!(
                        (got / 255.0 - wanted).abs() <= across * 0.125 + 1.0 / 255.0,
                        "{name}: ({column}, {row}) {got} for {wanted}"
                    );
                }
            }
        }
    }
}
#[test]
fn a_fill_far_from_its_origin_is_still_placed_on_its_pixels() {
    // Local coordinates beyond 2^24 hold no fraction in `f32`, so the
    // mask's own rectangle cannot say where its grid lies. The left edge
    // is at frame x 23.5: the mask starts at pixel 23, half covered.
    let left = 16_777_222.0f32;
    let path = Path::polygon([
        p(left, 0.0),
        p(left + 8.0, 0.0),
        p(left + 8.0, 4.0),
        p(left, 4.0),
    ])
    .unwrap();
    let mut scene = DisplayList {
        viewport: Viewport::new(64.0, 48.0, 1.0).unwrap(),
        ..Default::default()
    };
    let id = VectorId(scene.vectors.intern(&VectorGeometry::new(
        path,
        VectorStyle::Fill(FillRule::NonZero),
    )));
    scene.commands.push(DrawCommand::DrawVector {
        vector: id,
        origin: p(-20_971_504.0, 2.0),
        scale: 1.25,
        paint: Paint::Solid(Color::WHITE),
        clip: None,
    });
    let prepared = VectorRasterizer::default().prepare(&scene).unwrap();
    let (mask, rect) = placed(&prepared);
    assert_eq!((rect[0], rect[1]), (23.0, 2.0));
    assert_eq!(rect[2], f64::from(mask.width()));
    assert_eq!(mask.pixels()[0], 128);
    assert_eq!(mask.pixels()[1], 255);
}
#[test]
fn a_fill_reuses_its_coverage_at_the_same_position_within_a_pixel() {
    let viewport = Viewport::new(64.0, 48.0, 2.0).unwrap();
    let mut cache = VectorRasterizer::default();
    let pixels = |prepared: &DisplayList| placed(prepared).0.pixels().as_ptr();
    let first = cache.prepare(&square(viewport, (3.25, 4.75), 1.0)).unwrap();
    // Whole frame pixels away, at scale 2: the same phase.
    let moved = cache
        .prepare(&square(viewport, (10.75, 20.25), 1.0))
        .unwrap();
    assert_eq!(pixels(&first), pixels(&moved));
    assert_eq!(placed(&moved).1[0], placed(&first).1[0] + 15.0);
    // A quarter of a pixel further its edges fall elsewhere in their pixels.
    let shifted = cache
        .prepare(&square(viewport, (10.875, 20.25), 1.0))
        .unwrap();
    assert_ne!(pixels(&moved), pixels(&shifted));
    assert_ne!(placed(&moved).0.pixels(), placed(&shifted).0.pixels());
}
#[test]
fn coverage_held_below_the_displayed_size_keeps_its_reuse_and_stretch() {
    // A view factor of 32 is rasterized at eight pixels per unit.
    let viewport = Viewport::new(640.0, 480.0, 1.0).unwrap();
    let mut cache = VectorRasterizer::default();
    let first = cache
        .prepare(&square(viewport, (13.3, 14.7), 32.0))
        .unwrap();
    let moved = cache
        .prepare(&square(viewport, (19.1, 12.2), 32.0))
        .unwrap();
    let (mask, rect) = placed(&first);
    assert_eq!((mask.width(), mask.height()), (80, 80));
    assert!((rect[2] - 320.0).abs() < 1e-3 && (rect[0] - 13.3).abs() < 1e-3);
    assert_eq!(mask.pixels().as_ptr(), placed(&moved).0.pixels().as_ptr());
}
#[test]
fn a_frame_that_maps_positions_and_lengths_apart_stretches_large_fills() {
    // 64.4 logical pixels on 64: a ten-pixel mask drifts by 0.06 pixel,
    // more than the placement allows, so it is placed as given: eleven
    // logical units wide, which the frame draws a little narrower.
    let viewport = Viewport::new(64.4, 48.0, 1.0).unwrap();
    let prepared = VectorRasterizer::default()
        .prepare(&square(viewport, (3.3, 4.0), 1.0))
        .unwrap();
    let (mask, rect) = placed(&prepared);
    assert_eq!(mask.width(), 11);
    assert!((rect[2] - 11.0).abs() < 1e-4, "{rect:?}");
}

/// One stroke command: its path, style, origin, scale and clip.
type Stroke = (Path, StrokeStyle, Point, f32, Option<Rect>);

/// A scene of strokes over `viewport`, in order.
fn strokes(viewport: Viewport, strokes: &[Stroke]) -> DisplayList {
    let mut scene = DisplayList {
        viewport,
        ..Default::default()
    };
    for (path, style, origin, scale, clip) in strokes.iter().cloned() {
        let id = VectorId(
            scene
                .vectors
                .intern(&VectorGeometry::new(path, VectorStyle::Stroke(style))),
        );
        scene.commands.push(DrawCommand::DrawVector {
            vector: id,
            origin,
            scale,
            paint: Paint::Solid(Color::WHITE),
            clip,
        });
    }
    scene
}

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y).unwrap()
}

fn width(value: f32) -> StrokeStyle {
    StrokeStyle::new(Length::new(value).unwrap())
}

/// The parity corpus: each case a viewport and its strokes.
fn corpus() -> Result<Vec<(&'static str, DisplayList)>, Box<dyn std::error::Error>> {
    let unit = Viewport::new(64.0, 48.0, 1.0)?;
    let curve = PathBuilder::new()
        .move_to(p(6.0, 30.0))
        .quad_to(p(20.0, 2.0), p(34.0, 30.0))
        .cubic_to(p(40.0, 44.0), p(52.0, 4.0), p(58.0, 24.0))
        .build()?;
    let zigzag = Path::polyline([p(4.0, 40.0), p(20.0, 8.0), p(30.0, 40.0), p(44.0, 10.0)])?;
    let closed = Path::polygon([p(10.0, 10.0), p(50.0, 14.0), p(30.0, 38.0)])?;
    let dot = PathBuilder::new().move_to(p(20.5, 20.25)).close().build()?;
    // The review's near reversal: a tangent neighbor outside the hull.
    let reversal = PathBuilder::new()
        .move_to(p(0.0, 0.0))
        .quad_to(p(-0.001, 0.0), p(100.0, 0.0))
        .build()?;
    let none = Point::ZERO;
    Ok(vec![
        (
            "miter zigzag",
            strokes(unit, &[(zigzag.clone(), width(3.0), none, 1.0, None)]),
        ),
        (
            "round curves",
            strokes(
                unit,
                &[(
                    curve.clone(),
                    width(5.0)
                        .with_cap(LineCap::Round)
                        .with_join(LineJoin::Round),
                    none,
                    1.0,
                    None,
                )],
            ),
        ),
        (
            "square bevel curves",
            strokes(
                unit,
                &[(
                    curve.clone(),
                    width(4.0)
                        .with_cap(LineCap::Square)
                        .with_join(LineJoin::Bevel),
                    none,
                    1.0,
                    None,
                )],
            ),
        ),
        (
            "hairline",
            strokes(unit, &[(zigzag.clone(), width(0.4), none, 1.0, None)]),
        ),
        (
            "clipped",
            strokes(
                unit,
                &[(
                    curve.clone(),
                    width(6.0),
                    none,
                    1.0,
                    Some(Rect::new(12.3, 7.6, 25.1, 20.2)?),
                )],
            ),
        ),
        (
            "fractional origin",
            strokes(
                unit,
                &[(closed.clone(), width(2.5), p(0.37, 0.61), 1.0, None)],
            ),
        ),
        (
            "fractional scale and size",
            strokes(
                Viewport::new(63.3, 47.7, 1.25)?,
                &[
                    (
                        closed,
                        width(2.0).with_join(LineJoin::Round),
                        none,
                        1.0,
                        None,
                    ),
                    (zigzag, width(1.5), p(0.2, 0.1), 1.0, None),
                ],
            ),
        ),
        (
            "magnifying view",
            strokes(
                unit,
                &[(
                    curve,
                    width(0.5).with_cap(LineCap::Round),
                    // The quadratic's top, (20, 16), lands at (40, 12).
                    p(-200.0, -180.0),
                    12.0,
                    None,
                )],
            ),
        ),
        (
            "points",
            strokes(
                unit,
                &[
                    (
                        dot.clone(),
                        width(5.0).with_cap(LineCap::Round),
                        none,
                        1.0,
                        None,
                    ),
                    (
                        dot,
                        width(4.0).with_cap(LineCap::Square),
                        p(20.0, 4.0),
                        1.0,
                        None,
                    ),
                ],
            ),
        ),
        (
            "near reversal",
            strokes(
                unit,
                &[(
                    reversal,
                    width(2.0)
                        .with_cap(LineCap::Square)
                        .with_join(LineJoin::Round),
                    p(10.2, 10.0),
                    0.4,
                    None,
                )],
            ),
        ),
        (
            "far in a large frame",
            strokes(
                Viewport::new(13_107.0, 40.0, 1.25)?,
                &[(
                    Path::polyline([p(0.0, 0.0), p(9.0, 20.0), p(17.0, 3.0)])?,
                    width(2.0),
                    p(13_080.3, 6.7),
                    1.0,
                    None,
                )],
            ),
        ),
    ])
}

/// Every texel of a stroke's mask is its reference coverage at the frame
/// pixel, rounded to eight bits, and the mask lies on the stroke's span.
#[test]
fn stroke_masks_hold_the_reference_coverage_on_its_span() -> Result<(), Box<dyn std::error::Error>>
{
    for (name, scene) in corpus()? {
        let lowered = scene.rasterized()?;
        let extent = scene.viewport().frame_extent();
        let mapping = crate::FrameMapping::new(extent.width(), extent.height(), scene.viewport())?;
        let [sx, sy, _] = mapping.factors();
        assert_eq!(lowered.len(), scene.len(), "{name}: every stroke draws");
        for (command, drawn) in scene.commands().iter().zip(lowered.commands()) {
            let DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                clip,
                ..
            } = *command
            else {
                unreachable!("the corpus holds strokes");
            };
            let DrawCommand::DrawMask {
                mask,
                rect,
                clip: kept,
                ..
            } = *drawn
            else {
                panic!("{name}: a stroke lowers to a mask");
            };
            assert_eq!(kept, None, "{name}: the span is already clipped");
            let stroke = crate::PreparedStroke::new(
                scene.vector(vector).ok_or("the corpus's vector")?,
                origin,
                scale,
                clip,
                &mapping,
            )?
            .ok_or("the corpus's strokes draw")?;
            let [x0, y0, x1, y1] = stroke.span();
            let mask = lowered
                .mask(mask)
                .ok_or("the lowered scene holds its masks")?;
            assert_eq!(
                (mask.width(), mask.height()),
                (x1 - x0, y1 - y0),
                "{name}: one texel per pixel of the span"
            );
            for y in y0..y1 {
                for x in x0..x1 {
                    let expected = (stroke.coverage(x, y).coverage() * 255.0).round() as u8;
                    let texel = mask.pixels()[((y - y0) * mask.width() + x - x0) as usize];
                    assert_eq!(texel, expected, "{name}: pixel ({x}, {y})");
                }
            }
            // The rectangle maps back onto the span's pixel edges.
            let [rx, ry, rw, rh] = rect.values().map(f64::from);
            let bound = 2f64.powi(-8);
            for (actual, edge) in [
                (rx * sx, x0),
                (ry * sy, y0),
                ((rx + rw) * sx, x1),
                ((ry + rh) * sy, y1),
            ] {
                assert!(
                    (actual - f64::from(edge)).abs() <= bound,
                    "{name}: edge {actual} against {edge}"
                );
            }
        }
    }
    Ok(())
}

/// The allocation of a scene's only mask, which a reused mask shares.
fn allocation(scene: &DisplayList) -> *const u8 {
    assert_eq!(scene.masks().len(), 1);
    scene.masks()[0].pixels().as_ptr()
}

/// A stroke's mask is reused when every input of its preparation is
/// equal, and prepared again, as a fresh rasterizer prepares it, when
/// any one of them changes.
#[test]
fn a_stroke_mask_is_reused_only_when_every_input_is_equal() -> Result<(), Box<dyn std::error::Error>>
{
    let viewport = Viewport::new(32.0, 32.0, 1.0)?;
    let path = Path::polyline([p(4.0, 20.0), p(14.0, 6.0), p(26.0, 22.0)])?;
    let style = width(2.0);
    let base: Stroke = (path, style, p(1.0, 1.0), 1.0, None);
    let scene_of =
        |viewport: Viewport, stroke: &Stroke| strokes(viewport, std::slice::from_ref(stroke));
    let mut cache = VectorRasterizer::default();
    let first = cache.prepare(&scene_of(viewport, &base))?;
    let again = cache.prepare(&scene_of(viewport, &base))?;
    assert_eq!(
        allocation(&first),
        allocation(&again),
        "an unchanged stroke"
    );
    assert_eq!(first, again);

    let mut moved_path = base.clone();
    moved_path.0 = Path::polyline([p(4.0, 20.0), p(14.0, 7.0), p(26.0, 22.0)])?;
    let mut capped = base.clone();
    capped.1 = style.with_cap(LineCap::Round);
    let mut moved = base.clone();
    moved.2 = p(2.0, 1.0);
    let mut scaled = base.clone();
    scaled.3 = 1.001;
    let mut clipped = base.clone();
    clipped.4 = Some(Rect::new(0.0, 0.0, 12.0, 32.0)?);
    let changes = [
        ("path", viewport, moved_path),
        ("style", viewport, capped),
        ("origin", viewport, moved),
        ("command scale", viewport, scaled),
        ("clip", viewport, clipped),
        // The frame extent stays 32 by 32 pixels: one factor changes.
        ("sx", Viewport::new(32.2, 32.0, 1.0)?, base.clone()),
        ("sy", Viewport::new(32.0, 32.2, 1.0)?, base.clone()),
        (
            "viewport scale",
            Viewport::new(32.0, 32.0, 1.001)?,
            base.clone(),
        ),
        ("frame", Viewport::new(40.0, 32.0, 1.0)?, base.clone()),
    ];
    for (name, changed_viewport, changed) in changes {
        // A cache holding the base alone, as after a frame of it.
        let mut cache = VectorRasterizer::default();
        let reference = cache.prepare(&scene_of(viewport, &base))?;
        let scene = scene_of(changed_viewport, &changed);
        let prepared = cache.prepare(&scene)?;
        assert_ne!(
            allocation(&prepared),
            allocation(&reference),
            "{name}: prepared again"
        );
        assert_eq!(
            prepared,
            VectorRasterizer::default().prepare(&scene)?,
            "{name}: as a fresh preparation"
        );
    }
    Ok(())
}

/// In a frame far beyond 16 384 pixels, narrowing the mask's rectangle
/// to `f32` can move an edge across a pixel center; such a mask keeps
/// the command's clip, so it never draws outside it, where a mask
/// placed on the pixels carries none.
#[test]
fn a_mask_off_the_pixel_edges_keeps_its_clip() -> Result<(), Box<dyn std::error::Error>> {
    let wide = Viewport::from_physical(
        crate::PhysicalExtent::new(16_777_216, 1),
        2.672_406_447_681_879_6,
    )?;
    let clip = Rect::new(5_319_706.5, 0.0, 89.976_59, 1.0)?;
    let line = Path::polyline([p(5_319_690.0, 0.187), p(5_319_810.0, 0.187)])?;
    let lowered = strokes(
        wide,
        &[(line.clone(), width(1.0), Point::ZERO, 1.0, Some(clip))],
    )
    .rasterized()?;
    let DrawCommand::DrawMask {
        rect, clip: kept, ..
    } = lowered.commands()[0]
    else {
        panic!("a stroke lowers to a mask");
    };
    let extent = wide.frame_extent();
    let mapping = crate::FrameMapping::new(extent.width(), extent.height(), wide)?;
    assert!(
        !on_pixels(rect, &mapping),
        "the placement leaves the pixel edges"
    );
    assert_eq!(kept, Some(clip));
    // Within the range the same stroke's mask lies on the pixels.
    let near = strokes(
        Viewport::new(64.0, 8.0, 2.672_406_447_681_879_6)?,
        &[(
            line,
            width(1.0),
            p(-5_319_680.0, 0.0),
            1.0,
            Some(Rect::new(10.5, 0.0, 30.0, 1.0)?),
        )],
    )
    .rasterized()?;
    let DrawCommand::DrawMask { clip: kept, .. } = near.commands()[0] else {
        panic!("a stroke lowers to a mask");
    };
    assert_eq!(kept, None);
    Ok(())
}

/// A refused stroke leaves the last successful cache, which the next
/// preparation reuses.
#[test]
fn a_refused_stroke_keeps_the_previous_cache() -> Result<(), Box<dyn std::error::Error>> {
    let viewport = Viewport::new(32.0, 32.0, 1.0)?;
    let stroke: Stroke = (
        Path::polyline([p(4.0, 4.0), p(28.0, 20.0)])?,
        width(3.0),
        Point::ZERO,
        1.0,
        None,
    );
    let mut cache = VectorRasterizer::default();
    let first = cache.prepare(&strokes(viewport, std::slice::from_ref(&stroke)))?;
    let mut refused = stroke.clone();
    refused.3 = f32::NAN;
    assert!(
        cache
            .prepare(&strokes(viewport, &[stroke.clone(), refused]))
            .is_err()
    );
    let after = cache.prepare(&strokes(viewport, &[stroke]))?;
    assert_eq!(allocation(&after), allocation(&first));
    Ok(())
}

/// Each way a stroke can be refused reaches `prepare` with its error.
#[test]
fn stroke_refusals_reach_prepare() -> Result<(), Box<dyn std::error::Error>> {
    let refusal = |viewport: Viewport, path: Path, style: StrokeStyle| {
        VectorRasterizer::default()
            .prepare(&strokes(viewport, &[(path, style, Point::ZERO, 1.0, None)]))
            .err()
    };
    // Five thousand segments within one tile exceed its list.
    let crowded = (0..5000).map(|i| p(2.0 + i as f32 * 0.002, if i % 2 == 0 { 2.0 } else { 12.0 }));
    assert_eq!(
        refusal(
            Viewport::new(32.0, 32.0, 1.0)?,
            Path::polyline(crowded)?,
            width(1.0)
        ),
        Some(SceneError::TooComplex)
    );
    // A frame taller than the evaluation range.
    assert_eq!(
        refusal(
            Viewport::new(8.0, 70_000.0, 1.0)?,
            Path::polyline([p(4.0, -10.0), p(4.0, 70_010.0)])?,
            width(1.0)
        ),
        Some(SceneError::Stroke(crate::StrokePrepareError::OutOfRange))
    );
    // A curve whose flattening exceeds its budget.
    let wild = PathBuilder::new()
        .move_to(Point::ZERO)
        .quad_to(p(0.0, f32::MAX), p(1.0, 0.0))
        .build()?;
    assert_eq!(
        refusal(Viewport::new(32.0, 32.0, 1.0)?, wild, width(1.0)),
        Some(SceneError::Path(PathError::TooLarge))
    );
    // A span whose mask would exceed the mask limit.
    assert_eq!(
        refusal(
            Viewport::new(4100.0, 4100.0, 1.0)?,
            Path::polyline([p(-10.0, 2050.0), p(4110.0, 2050.0)])?,
            width(4200.0)
        ),
        Some(SceneError::CoverageTooLarge)
    );
    Ok(())
}

/// A viewport whose frame has no pixels draws no stroke and builds no
/// mapping; scenes of only fills or only strokes prepare as before.
#[test]
fn a_frame_without_pixels_skips_its_strokes() -> Result<(), Box<dyn std::error::Error>> {
    let stroke: Stroke = (
        Path::polyline([p(0.0, 0.0), p(0.3, 0.3)])?,
        width(1.0),
        Point::ZERO,
        1.0,
        None,
    );
    let tiny = Viewport::new(0.3, 0.3, 1.0)?;
    assert_eq!(tiny.frame_extent().width(), 0);
    let lowered = strokes(tiny, std::slice::from_ref(&stroke)).rasterized()?;
    assert!(lowered.is_empty());
    assert_eq!(
        strokes(Viewport::new(8.0, 8.0, 1.0)?, &[stroke])
            .rasterized()?
            .len(),
        1
    );
    assert_eq!(scene(Color::WHITE, 16.0).rasterized()?.len(), 1);
    Ok(())
}

/// A long trace whose outline fill would exceed the coverage budget is
/// within the stroke's budgets; the same points filled are still refused.
#[test]
fn the_coverage_budget_bounds_fills_only() -> Result<(), Box<dyn std::error::Error>> {
    let count = 12_000;
    let trace = || {
        Path::polyline((0..count).map(|i| {
            p(
                i as f32 * 2000.0 / count as f32,
                if i % 2 == 0 { 0.0 } else { 500.0 },
            )
        }))
    };
    let viewport = Viewport::new(2000.0, 500.0, 1.0)?;
    assert!(
        strokes(viewport, &[(trace()?, width(1.0), Point::ZERO, 1.0, None)])
            .rasterized()
            .is_ok()
    );
    let mut filled = DisplayList {
        viewport,
        ..Default::default()
    };
    let id = VectorId(filled.vectors.intern(&VectorGeometry::new(
        trace()?,
        VectorStyle::Fill(FillRule::NonZero),
    )));
    filled.commands.push(DrawCommand::DrawVector {
        vector: id,
        origin: Point::ZERO,
        scale: 1.0,
        paint: Paint::Solid(Color::WHITE),
        clip: None,
    });
    assert_eq!(filled.rasterized().err(), Some(SceneError::TooComplex));
    Ok(())
}

#[test]
fn a_non_finite_scale_is_non_finite_and_a_non_positive_one_is_not_positive() {
    use crate::GeometryError;
    let with_scale = |scale: f32| {
        let mut scene = scene(Color::WHITE, 16.0);
        if let Some(DrawCommand::DrawVector { scale: s, .. }) = scene.commands.first_mut() {
            *s = scale;
        }
        scene
    };
    let mut cache = VectorRasterizer::default();
    for (scale, expected) in [
        (f32::NAN, GeometryError::NonFinite),
        (f32::INFINITY, GeometryError::NonFinite),
        (f32::NEG_INFINITY, GeometryError::NonFinite),
        (0.0, GeometryError::NonPositiveScale),
        (-1.0, GeometryError::NonPositiveScale),
    ] {
        assert_eq!(
            cache.prepare(&with_scale(scale)),
            Err(SceneError::Geometry(expected)),
            "scale {scale}"
        );
    }
}

#[test]
fn vector_rasterizer_passes_external_textures_through_unchanged() {
    use crate::{ExternalTextureAlpha, ExternalTextureId, ImageSampling, QuarterTurn};

    let viewport = Viewport::new(64.0, 64.0, 1.0).unwrap();
    let mut scene = DisplayList::new(viewport, Color::BACKGROUND);
    let rect = Rect::new(4.0, 6.0, 32.0, 24.0).unwrap();
    let clip = Some(Rect::new(0.0, 0.0, 40.0, 40.0).unwrap());
    let id = ExternalTextureId::from_raw(9).unwrap();
    let tint = Color::from_linear(0.5, 0.75, 1.0, 0.8).unwrap();
    let cmd = DrawCommand::draw_external_texture(
        rect,
        id,
        ImageSampling::Nearest,
        QuarterTurn::Right,
        ExternalTextureAlpha::Opaque,
        tint,
        clip,
    );
    scene.push(cmd);

    let mut rasterizer = VectorRasterizer::default();
    let lowered_fills = rasterizer.prepare_fills(&scene).unwrap();
    assert_eq!(lowered_fills.commands(), &[cmd]);
    let lowered_all = rasterizer.prepare(&scene).unwrap();
    assert_eq!(lowered_all.commands(), &[cmd]);
}

#[test]
fn vector_geometry_content_key_distinguishes_styles() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::HashSet;

    let path = Path::polygon([
        Point::new(0.0, 0.0)?,
        Point::new(16.0, 0.0)?,
        Point::new(16.0, 16.0)?,
        Point::new(0.0, 16.0)?,
    ])?;
    let base_stroke = StrokeStyle::new(Length::new(2.0)?);
    let styles = [
        VectorStyle::Fill(FillRule::NonZero),
        VectorStyle::Fill(FillRule::EvenOdd),
        VectorStyle::Stroke(base_stroke),
        VectorStyle::Stroke(StrokeStyle::new(Length::new(4.0)?)),
        VectorStyle::Stroke(base_stroke.with_cap(LineCap::Round)),
        VectorStyle::Stroke(base_stroke.with_join(LineJoin::Bevel)),
        VectorStyle::Stroke(base_stroke.with_miter_limit(8.0)?),
    ];
    let geometries: Vec<_> = styles
        .into_iter()
        .map(|style| VectorGeometry::new(path.clone(), style))
        .collect();
    let keys: HashSet<_> = geometries.iter().map(VectorGeometry::content_key).collect();
    assert_eq!(keys.len(), geometries.len());

    // Equal geometry and style produce the same key.
    let same = VectorGeometry::new(path.clone(), VectorStyle::Stroke(base_stroke));
    assert_eq!(same, geometries[2]);
    assert_eq!(same.content_key(), geometries[2].content_key());

    // Signed zero normalizes identically under hash_f32.
    let pos_zero = VectorGeometry::new(
        path.clone(),
        VectorStyle::Stroke(StrokeStyle::new(Length::new(0.0)?)),
    );
    let neg_zero = VectorGeometry::new(
        path,
        VectorStyle::Stroke(StrokeStyle::new(Length::new(-0.0)?)),
    );
    assert_eq!(pos_zero, neg_zero);
    assert_eq!(pos_zero.content_key(), neg_zero.content_key());
    Ok(())
}
