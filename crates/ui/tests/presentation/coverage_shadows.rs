//! Coverage shadows: text, mask and path casters, their lowering and their
//! agreement with the analytic box shadow.
use pert_ui::component::*;
use pert_ui::prelude::*;
use std::time::Duration;

/// The scene of `root` in a `width` × `height` light-theme window at `scale`,
/// explicitly pinned to Noto reference fonts.
fn scene_of(
    root: Element,
    width: f32,
    height: f32,
    scale: f32,
) -> Result<(Runtime, DisplayList), Box<dyn std::error::Error>> {
    scene_with_fonts(root, width, height, scale, crate::support::noto_fonts())
}

fn scene_with_fonts(
    root: Element,
    width: f32,
    height: f32,
    scale: f32,
    fonts: pert_ui::FontSource,
) -> Result<(Runtime, DisplayList), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(fonts);
    ui.set_viewport(Viewport::new(width, height, f64::from(scale))?)?;
    ui.theme().set_mode(ThemeMode::Light)?;
    ui.mount_tree(root)?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    Ok((ui, scene))
}

fn black() -> Result<Color, DrawError> {
    Ok(Color::from_linear(0.0, 0.0, 0.0, 1.0)?)
}

fn mask_casters(scene: &DisplayList) -> Vec<(Rect, Shadow, Color)> {
    scene
        .commands()
        .iter()
        .filter_map(|c| match *c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Mask { rect, .. },
                shadow,
                color,
                ..
            } => Some((rect, shadow, color)),
            _ => None,
        })
        .collect()
}

#[test]
fn label_shadow_is_one_mask_caster_recorded_before_the_text()
-> Result<(), Box<dyn std::error::Error>> {
    let glow = Shadow::new(Length::new(6.0)?).with_spread(1.0)?;
    let (_, scene) = scene_of(
        Element::new(
            "row",
            Row::new([Element::new(
                "title",
                Label::new(
                    RichText::new()
                        .text("Two ")
                        .span(TextSpan::new("colors").color_role(ColorRole::Primary)),
                )
                .style(TextStyle::Heading)
                .shadow(glow, black()?),
            )]),
        ),
        200.0,
        60.0,
        1.0,
    )?;
    let casters = mask_casters(&scene);
    // Both spans cast one shadow, so the glow is not doubled where they meet.
    assert_eq!(casters.len(), 1, "{casters:?}");
    assert_eq!(casters[0].1, glow);
    let first_shadow = scene
        .commands()
        .iter()
        .position(|c| matches!(c, DrawCommand::DrawShadow { .. }));
    let first_text = scene
        .commands()
        .iter()
        .position(|c| matches!(c, DrawCommand::DrawMask { .. }));
    assert!(
        first_shadow < first_text,
        "the shadow is drawn under the text"
    );
    Ok(())
}

#[test]
fn a_changed_label_shadow_repaints_without_layout() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    let mode = ui.signal(0u8);
    let soft = Shadow::new(Length::new(4.0)?);
    let glow = soft.with_spread(2.0)?;
    ui.mount_tree(Element::new(
        "dyn",
        Dynamic::new(mode.read_only(), move |_, mode| {
            let label = Label::new("Shadowed");
            Element::new(
                "label",
                match *mode {
                    0 => label,
                    1 => label.shadow(soft, Color::from_srgb8(0, 0, 0, 160)),
                    2 => label.shadow_role(glow, ColorRole::Primary),
                    _ => label.shadow_role(glow, ColorRole::Shadow),
                },
            )
        }),
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    ui.set_profiling(true)?;
    let mut colors = Vec::new();
    for next in 1..=3 {
        ui.clear_profile()?;
        mode.set(next)?;
        ui.flush(Duration::ZERO)?;
        let scene = ui.paint()?;
        let casters = mask_casters(&scene);
        assert_eq!(casters.len(), 1, "mode {next}");
        assert_eq!(casters[0].1, if next == 1 { soft } else { glow });
        colors.push(casters[0].2);
        // The rebuilding `Dynamic` measures itself; the label does not.
        assert!(
            ui.profile().stats.iter().all(|stat| stat.key != "label"
                || !matches!(
                    stat.operation,
                    pert_ui::ProfileOperation::Measure | pert_ui::ProfileOperation::Arrange
                )),
            "mode {next}: the label was laid out again"
        );
    }
    // A new role alone repaints in its color.
    assert_ne!(colors[1], colors[2]);
    Ok(())
}

#[test]
fn label_shadow_role_follows_the_theme() -> Result<(), Box<dyn std::error::Error>> {
    let shadow = Shadow::new(Length::new(4.0)?);
    let (mut ui, scene) = scene_of(
        Element::new(
            "row",
            Row::new([Element::new(
                "title",
                Label::new("Armed").shadow_role(shadow, ColorRole::Primary),
            )]),
        ),
        200.0,
        60.0,
        1.0,
    )?;
    let light = mask_casters(&scene)[0].2;
    ui.theme().set_mode(ThemeMode::Dark)?;
    ui.flush(Duration::ZERO)?;
    let dark = mask_casters(&ui.paint()?)[0].2;
    assert_ne!(light, dark);
    Ok(())
}

#[test]
fn label_without_ink_or_with_a_clear_shadow_records_none() -> Result<(), Box<dyn std::error::Error>>
{
    let shadow = Shadow::new(Length::new(4.0)?);
    let (_, scene) = scene_of(
        Element::new(
            "row",
            Row::new([
                Element::new("blank", Label::new("   ").shadow(shadow, black()?)),
                Element::new(
                    "clear",
                    Label::new("Text").shadow(shadow, Color::from_linear(0.0, 0.0, 0.0, 0.0)?),
                ),
            ]),
        ),
        200.0,
        60.0,
        1.0,
    )?;
    assert!(mask_casters(&scene).is_empty());
    Ok(())
}

#[cfg(feature = "cpu")]
mod rendered {
    use super::*;
    use pert_ui::cpu::CpuRenderer;

    type Draw = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

    /// A component that fills its allocation with `draw`.
    struct Canvas(Draw, Size);
    impl Component for Canvas {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(self.1)
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            (self.0)(p)
        }
    }

    fn canvas(size: (f32, f32), draw: Draw) -> Result<Element, Box<dyn std::error::Error>> {
        Ok(Element::new(
            "frame",
            Container::new(Element::new(
                "canvas",
                Canvas(draw, Size::new(size.0, size.1)?),
            ))
            .background(Color::WHITE),
        ))
    }

    fn render(scene: &DisplayList) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(CpuRenderer::new().render(scene)?.pixels().to_vec())
    }

    fn max_difference(a: &[u8], b: &[u8]) -> u8 {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn label_shadow_reaches_past_the_label_and_follows_the_glyphs()
    -> Result<(), Box<dyn std::error::Error>> {
        // A hard shadow moved well below the label lies outside its
        // allocation, where the shadow color shows unblended with the text.
        let hard = Shadow::new(Length::new(0.0)?).with_offset(Point::new(0.0, 30.0)?);
        let red = Color::from_linear(1.0, 0.0, 0.0, 1.0)?;
        let label = |shadow: Option<Shadow>| {
            let label = Label::new("Shadow").style(TextStyle::Heading);
            Element::new(
                "frame",
                Container::new(Element::new(
                    "col",
                    Column::new([Element::new(
                        "title",
                        match shadow {
                            Some(shadow) => label.shadow(shadow, red),
                            None => label,
                        },
                    )]),
                ))
                .background(Color::WHITE)
                .padding(4),
            )
        };
        let shadowed = render(&scene_of(label(Some(hard)), 200.0, 80.0, 1.0)?.1)?;
        let plain = render(&scene_of(label(None), 200.0, 80.0, 1.0)?.1)?;
        let red = shadowed
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[0] == 255 && p[1] == 0 && p[2] == 0)
            .map(|(i, _)| i / 200)
            .collect::<Vec<_>>();
        assert!(
            !red.is_empty(),
            "a hard shadow keeps the full color on solid ink"
        );
        // The heading's line is under 30 px tall, so solid shadow rows lie
        // below where the text itself is drawn.
        assert!(red.iter().all(|&row| row >= 30), "{red:?}");
        // Above the shadow nothing changed.
        assert_eq!(shadowed[..30 * 200 * 4], plain[..30 * 200 * 4]);
        Ok(())
    }

    /// Places its one child over the left half of its 200 × 40 allocation,
    /// 20 pixels tall, without clipping it.
    struct Narrow(Option<Element>);
    impl Component for Narrow {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.0.take().into_iter().collect()
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(200.0, 40.0)?)
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            cx.place(0, Rect::new(0.0, 0.0, 100.0, 20.0)?)
        }
        fn clips_children(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_label_cut_at_its_edge_casts_no_shadow_from_hidden_glyphs()
    -> Result<(), Box<dyn std::error::Error>> {
        // An outline moved down past the label's 20-pixel height.
        let outline = Shadow::new(Length::new(0.0)?)
            .with_spread(2.0)?
            .with_offset(Point::new(0.0, 10.0)?);
        let text = "A long diagnostic message that does not fit";
        // Rich content with an icon is cut at the label's edge; plain text is
        // shortened with an ellipsis and casts its shadow past the edge.
        for rich in [true, false] {
            let grid = |shadowed: bool| -> Result<Element, Box<dyn std::error::Error>> {
                let mut label = if rich {
                    Label::new(RichText::new().icon(Icon::Info).gap().text(text))
                } else {
                    Label::new(text).leading_icon(Icon::Info)
                }
                .overflow(TextOverflow::Ellipsis);
                if shadowed {
                    label = label.shadow(outline, black()?);
                }
                Ok(Element::new(
                    "frame",
                    Container::new(Element::new("narrow", Narrow(Some(label.key("label")))))
                        .background(Color::WHITE),
                ))
            };
            let (ui, scene) = scene_of(grid(true)?, 200.0, 40.0, 1.0)?;
            let shadowed = render(&scene)?;
            let plain = render(&scene_of(grid(false)?, 200.0, 40.0, 1.0)?.1)?;
            let label = ui
                .inspect()
                .components
                .into_iter()
                .find(|c| c.key == "label")
                .and_then(|c| c.details.box_model.border_box)
                .ok_or("the label is laid out")?;
            let right = (label[0] + label[2]).ceil() as usize;
            let bottom = (label[1] + label[3]).ceil() as usize;
            // Every pixel outside the label's allocation.
            let outside = |frame: &[u8]| {
                (0..40)
                    .flat_map(|y| (0..200).map(move |x| (x, y)))
                    .filter(|&(x, y)| x >= right || y >= bottom)
                    .map(|(x, y)| frame[(y * 200 + x) * 4])
                    .collect::<Vec<_>>()
            };
            if rich {
                assert!(
                    outside(&shadowed) == outside(&plain),
                    "hidden glyphs cast a shadow past the allocation"
                );
            } else {
                assert!(
                    outside(&shadowed) != outside(&plain),
                    "the shortened text's shadow reaches past its allocation"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn mask_shadow_agrees_with_the_box_shadow_of_the_same_rectangle()
    -> Result<(), Box<dyn std::error::Error>> {
        for (blur, spread, scale) in [
            (0.0, 0.0, 1.0),
            (8.0, 0.0, 1.0),
            (6.0, 3.0, 1.0),
            (10.0, -2.0, 2.0),
            (0.0, -2.0, 1.0),
            (4.0, 0.0, 2.0),
        ] {
            let shadow = Shadow::new(Length::new(blur)?)
                .with_spread(spread)?
                .with_offset(Point::new(3.0, 5.0)?);
            let color = Color::from_linear(0.0, 0.0, 0.0, 0.8)?;
            let boxed = canvas(
                (120.0, 90.0),
                Box::new(move |p| {
                    p.shadow_shape(
                        Rect::new(30.0, 25.0, 50.0, 30.0)?,
                        Shape::RECTANGLE,
                        shadow,
                        color,
                    );
                    Ok(())
                }),
            )?;
            let masked = canvas(
                (120.0, 90.0),
                Box::new(move |p| {
                    // At its drawn pixel size, as the box is evaluated.
                    let (w, h) = ((50.0 * scale) as u32, (30.0 * scale) as u32);
                    let mask = MaskImage::new(w, h, vec![255; (w * h) as usize])?;
                    p.shadow_mask(&mask, Rect::new(30.0, 25.0, 50.0, 30.0)?, shadow, color);
                    Ok(())
                }),
            )?;
            let a = render(&scene_of(boxed, 120.0, 90.0, scale)?.1)?;
            let b = render(&scene_of(masked, 120.0, 90.0, scale)?.1)?;
            // The mask's spread is Euclidean, so it rounds the corners the
            // box keeps square: compare beside the edges, two blur radii
            // (four σ) from the corners.
            let width = (120.0 * scale) as usize;
            let along = |at: usize, start: f32, extent: f32| {
                let at = at as f32 / scale + 0.5 / scale;
                at >= start + 2.0 * blur && at <= start + extent - 2.0 * blur
            };
            let difference = a
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0.iter())
                .enumerate()
                .filter(|(i, _)| {
                    spread == 0.0 || along(i % width, 33.0, 50.0) || along(i / width, 30.0, 30.0)
                })
                .map(|(_, (a, b))| max_difference(a, b))
                .max()
                .unwrap_or(0);
            assert!(
                difference <= 2,
                "blur {blur}, spread {spread}, scale {scale}: {difference}/255"
            );
        }
        Ok(())
    }

    /// The coverage of a rounded rectangle `w × h` frame pixels with corner
    /// `radius`, sampled 16 × 16 times a pixel.
    fn rounded_coverage(w: u32, h: u32, radius: f64) -> Vec<u8> {
        let inside = |x: f64, y: f64| {
            let cx = x.clamp(radius, f64::from(w) - radius);
            let cy = y.clamp(radius, f64::from(h) - radius);
            (x - cx).hypot(y - cy) <= radius
        };
        let mut pixels = Vec::new();
        for py in 0..h {
            for px in 0..w {
                let hits = (0..256)
                    .filter(|i| {
                        let x = f64::from(px) + (f64::from(i % 16) + 0.5) / 16.0;
                        let y = f64::from(py) + (f64::from(i / 16) + 0.5) / 16.0;
                        inside(x, y)
                    })
                    .count();
                pixels.push((hits as f64 * 255.0 / 256.0).round() as u8);
            }
        }
        pixels
    }

    #[test]
    fn rounded_mask_shadow_agrees_with_the_box_shadow_in_both_tones()
    -> Result<(), Box<dyn std::error::Error>> {
        // A rounded rectangle on whole frame pixels at each scale, its mask
        // sampled at the frame's pixels as the box is evaluated.
        let rect = Rect::new(32.0, 24.0, 40.0, 32.0)?;
        for scale in [1.0_f32, 1.25, 2.0] {
            for (shadow_color, background) in [
                (Color::from_linear(0.0, 0.0, 0.0, 0.8)?, Color::WHITE),
                (Color::WHITE, black()?),
            ] {
                let shadow = Shadow::new(Length::new(8.0)?).with_offset(Point::new(2.0, 3.0)?);
                let shape = Shape::rounded(Length::new(8.0)?);
                let draw = move |masked: bool| {
                    Box::new(move |p: &mut Painter| {
                        p.fill_rect(Rect::new(0.0, 0.0, 110.0, 90.0)?, background);
                        if masked {
                            let (w, h) = ((40.0 * scale) as u32, (32.0 * scale) as u32);
                            let pixels = rounded_coverage(w, h, 8.0 * f64::from(scale));
                            p.shadow_mask(
                                &MaskImage::new(w, h, pixels)?,
                                rect,
                                shadow,
                                shadow_color,
                            );
                        } else {
                            p.shadow_shape(rect, shape, shadow, shadow_color);
                        }
                        Ok(())
                    }) as Draw
                };
                let a =
                    render(&scene_of(canvas((110.0, 90.0), draw(false))?, 110.0, 90.0, scale)?.1)?;
                let b =
                    render(&scene_of(canvas((110.0, 90.0), draw(true))?, 110.0, 90.0, scale)?.1)?;
                let difference = max_difference(&a, &b);
                let limit = if background == Color::WHITE { 2 } else { 3 };
                assert!(
                    difference <= limit,
                    "scale {scale}, background {background:?}: {difference}/255 sRGB"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn turned_mask_shadow_blurs_each_axis_by_its_own_stretch()
    -> Result<(), Box<dyn std::error::Error>> {
        // A 20 × 10 mask turned onto a 10 × 40 rectangle: its x runs down
        // the rectangle two frame pixels a pixel, its y across one a pixel.
        let shadow = Shadow::new(Length::new(10.0)?)
            .with_spread(2.0)?
            .with_offset(Point::new(2.0, 3.0)?);
        let color = Color::from_linear(0.0, 0.0, 0.0, 0.8)?;
        let rect = Rect::new(40.0, 30.0, 10.0, 40.0)?;
        let boxed = canvas(
            (100.0, 100.0),
            Box::new(move |p| {
                p.shadow_shape(rect, Shape::RECTANGLE, shadow, color);
                Ok(())
            }),
        )?;
        let turned = canvas(
            (100.0, 100.0),
            Box::new(move |p| {
                let mask = MaskImage::new(20, 10, vec![255; 200])?;
                p.shadow_mask_turned(&mask, rect, shadow, color, QuarterTurn::Right);
                Ok(())
            }),
        )?;
        let a = render(&scene_of(boxed, 100.0, 100.0, 1.0)?.1)?;
        let b = render(&scene_of(turned, 100.0, 100.0, 1.0)?.1)?;
        // Along the long sides, away from the corners the spread rounds.
        let row = |pixels: &[u8], y: usize| pixels[y * 400..(y + 1) * 400].to_vec();
        let difference = max_difference(&row(&a, 53), &row(&b, 53));
        assert!(difference <= 3, "{difference}/255");
        Ok(())
    }

    #[test]
    fn repeated_frames_draw_the_derived_shadow_alike() -> Result<(), Box<dyn std::error::Error>> {
        let glow = Shadow::new(Length::new(6.0)?).with_spread(1.0)?;
        let (mut ui, scene) = scene_of(
            Element::new(
                "frame",
                Container::new(Element::new(
                    "title",
                    Label::new("Again").shadow(glow, black()?),
                ))
                .background(Color::WHITE)
                .padding(10),
            ),
            120.0,
            50.0,
            1.5,
        )?;
        let mut renderer = CpuRenderer::new();
        let first = renderer.render(&scene)?.pixels().to_vec();
        let again = renderer.render(&ui.paint()?)?.pixels().to_vec();
        assert_eq!(first, again);
        assert!(first.as_chunks::<4>().0.iter().any(|p| p[0] < 255));
        Ok(())
    }

    /// The pixels of `frame`, `width` frame pixels wide, inside `rect`.
    fn crop(frame: &[u8], width: usize, rect: [usize; 4]) -> Vec<u8> {
        let [x, y, w, h] = rect;
        (y..y + h)
            .flat_map(|row| frame[(row * width + x) * 4..(row * width + x + w) * 4].to_vec())
            .collect()
    }

    #[test]
    fn a_clip_does_not_become_an_edge_of_a_shrunk_path_shadow()
    -> Result<(), Box<dyn std::error::Error>> {
        // Geometry far larger than the clip: shrunk by ten pixels it still
        // covers the clip, which must not erode from its own edges.
        let color = Color::from_linear(0.0, 0.0, 0.0, 0.7)?;
        let clip = Rect::new(30.0, 20.0, 40.0, 40.0)?;
        for blur in [0.0, 4.0] {
            let shadow = Shadow::new(Length::new(blur)?).with_spread(-10.0)?;
            let fill = VectorStyle::Fill(FillRule::NonZero);
            let stroke = VectorStyle::Stroke(StrokeStyle::new(Length::new(60.0)?));
            for style in [fill, stroke] {
                let draw = move |clipped: bool| -> Result<Element, Box<dyn std::error::Error>> {
                    canvas(
                        (100.0, 80.0),
                        Box::new(move |p| {
                            let path = match style {
                                VectorStyle::Fill(_) => Path::polygon([
                                    Point::new(-50.0, -50.0)?,
                                    Point::new(150.0, -50.0)?,
                                    Point::new(150.0, 130.0)?,
                                    Point::new(-50.0, 130.0)?,
                                ])?,
                                _ => Path::polyline([
                                    Point::new(-50.0, 40.0)?,
                                    Point::new(150.0, 40.0)?,
                                ])?,
                            };
                            if clipped {
                                p.with_clip(clip, |p| p.shadow_path(&path, style, shadow, color))
                            } else {
                                p.shadow_path(&path, style, shadow, color)
                            }
                        }),
                    )
                };
                let whole = render(&scene_of(draw(false)?, 100.0, 80.0, 1.0)?.1)?;
                let cut = render(&scene_of(draw(true)?, 100.0, 80.0, 1.0)?.1)?;
                let inside = [30, 20, 40, 40];
                assert_eq!(
                    crop(&whole, 100, inside),
                    crop(&cut, 100, inside),
                    "blur {blur}, {style:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn shadows_beyond_their_clip_are_left_out_with_their_resources()
    -> Result<(), Box<dyn std::error::Error>> {
        let black = black()?;
        let scene_at = |at: f32| -> Result<DisplayList, Box<dyn std::error::Error>> {
            let draw: Draw = Box::new(move |p| {
                let mask = MaskImage::new(2, 2, vec![255; 4])?;
                let square = Path::polygon([
                    Point::new(at, at)?,
                    Point::new(at + 8.0, at)?,
                    Point::new(at + 8.0, at + 8.0)?,
                    Point::new(at, at + 8.0)?,
                ])?;
                let soft = Shadow::new(Length::new(4.0)?).with_spread(1.0)?;
                p.with_clip(Rect::new(0.0, 0.0, 30.0, 30.0)?, |p| {
                    p.shadow_mask(&mask, Rect::new(at, at, 8.0, 8.0)?, soft, black);
                    p.shadow_path(&square, VectorStyle::Fill(FillRule::NonZero), soft, black)
                })
            });
            Ok(scene_of(canvas((100.0, 100.0), draw)?, 100.0, 100.0, 1.0)?.1)
        };
        // Within reach of the clip: both shadows and their resources stay.
        let near = scene_at(34.0)?;
        let shadows = |scene: &DisplayList| {
            scene
                .commands()
                .iter()
                .filter(|c| matches!(c, DrawCommand::DrawShadow { .. }))
                .count()
        };
        assert_eq!(shadows(&near), 2);
        assert!(!near.masks().is_empty() && !near.vectors().is_empty());
        // Beyond it: neither is drawn, and their resources are not carried.
        let far = scene_at(60.0)?;
        assert_eq!(shadows(&far), 0);
        assert!(far.masks().is_empty() && far.vectors().is_empty());
        Ok(())
    }

    #[test]
    fn a_wide_spread_is_bounded_in_frame_pixels() -> Result<(), Box<dyn std::error::Error>> {
        // A 10.4-unit window has a 10-pixel frame, so a pixel is 1.04 units
        // and a 200-pixel spread reaches 208 units: from a square 217.6
        // units in, the shadow's edge crosses the window's last pixel.
        let draw: Draw = Box::new(|p| {
            let square = Path::polygon([
                Point::new(217.6, 0.0)?,
                Point::new(225.6, 0.0)?,
                Point::new(225.6, 8.0)?,
                Point::new(217.6, 8.0)?,
            ])?;
            let outline = Shadow::new(Length::new(0.0)?).with_spread(200.0)?;
            p.shadow_path(
                &square,
                VectorStyle::Fill(FillRule::NonZero),
                outline,
                black()?,
            )
        });
        let (ui, scene) = scene_of(canvas((10.4, 10.4), draw)?, 10.4, 10.4, 1.0)?;
        assert_eq!(ui.viewport().frame_extent().width(), 10);
        assert!(
            scene
                .commands()
                .iter()
                .any(|c| matches!(c, DrawCommand::DrawShadow { .. })),
            "the shadow is kept"
        );
        let frame = render(&scene)?;
        assert!(frame[9 * 4] < 200, "the last pixel is partly covered");
        Ok(())
    }

    #[test]
    fn a_magnified_fill_does_not_erode_from_its_raster_cut()
    -> Result<(), Box<dyn std::error::Error>> {
        // At 32× a fill is held at 8 pixels a unit, so its coverage pixels
        // are four frame pixels wide. A square far larger than the window,
        // shrunk by one unit, still covers the whole window.
        let black = black()?;
        for spread in [-1.0_f32, -0.95, -0.9, -0.8] {
            for shift in [0.0_f32, 1.3, 2.6, 3.9] {
                let mut ui = crate::support::noto_runtime();
                ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
                let zoom = ZoomController::new(&ui);
                let canvas = Canvas(
                    Box::new(move |p| {
                        let square = Path::polygon([
                            Point::new(0.0, 0.0)?,
                            Point::new(200.0, 0.0)?,
                            Point::new(200.0, 200.0)?,
                            Point::new(0.0, 200.0)?,
                        ])?;
                        let shadow = Shadow::new(Length::new(0.0)?).with_spread(spread)?;
                        p.shadow_path(&square, VectorStyle::Fill(FillRule::NonZero), shadow, black)
                    }),
                    Size::new(200.0, 200.0)?,
                );
                ui.mount_tree(Element::new(
                    "view",
                    ZoomView::new([(Point::new(-100.0, -100.0)?, Element::new("square", canvas))])
                        .scale_limits(ScaleLimits::new(ViewScale::MIN, ViewScale::MAX))
                        .controller(&zoom),
                ))?;
                ui.flush(Duration::ZERO)?;
                let at = Point::new(200.0 + shift, 150.0 + shift)?;
                zoom.set(ViewTransform::new(ViewScale::new(32.0)?, at))?;
                ui.flush(Duration::ZERO)?;
                let frame = render(&ui.paint()?)?;
                let light = frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0] != 0)
                    .count();
                assert_eq!(
                    light, 0,
                    "spread {spread}, shift {shift}: inside the shrunk square"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_sharp_miter_and_its_shadow_reach_a_clip_their_path_misses()
    -> Result<(), Box<dyn std::error::Error>> {
        // The turn's miter ratio is about 48: its tip, and the antialiasing
        // ramp along it, reach about 45 pixels past the vertex at 60, so into
        // a clip from x = 92 the path itself is far from. A stroke thinner
        // than a pixel is drawn a pixel wide and reaches as far.
        let clip = Rect::new(92.0, 0.0, 28.0, 80.0)?;
        let black = black()?;
        for width in [0.1_f32, 1.0] {
            let style = StrokeStyle::new(Length::new(width)?)
                .with_join(LineJoin::Miter)
                .with_miter_limit(50.0)?;
            for shadowed in [false, true] {
                let draw = move |clipped: bool| -> Result<Element, Box<dyn std::error::Error>> {
                    canvas(
                        (120.0, 80.0),
                        Box::new(move |p| {
                            let turn = Path::polyline([
                                Point::new(0.0, 39.75)?,
                                Point::new(60.0, 38.5)?,
                                Point::new(0.0, 37.25)?,
                            ])?;
                            let hard =
                                Shadow::new(Length::new(0.0)?).with_offset(Point::new(0.0, 4.0)?);
                            let draw = |p: &mut Painter| {
                                if shadowed {
                                    p.shadow_path(&turn, VectorStyle::Stroke(style), hard, black)
                                } else {
                                    p.stroke_path(&turn, style, black)
                                }
                            };
                            if clipped {
                                p.with_clip(clip, draw)
                            } else {
                                draw(p)
                            }
                        }),
                    )
                };
                let whole = render(&scene_of(draw(false)?, 120.0, 80.0, 1.0)?.1)?;
                let cut = render(&scene_of(draw(true)?, 120.0, 80.0, 1.0)?.1)?;
                let inside = [92, 0, 28, 80];
                let case = format!("width {width}, shadow {shadowed}");
                assert!(
                    crop(&whole, 120, inside).iter().any(|v| *v < 255),
                    "{case}: the miter reaches x = 92"
                );
                assert!(
                    crop(&whole, 120, inside) == crop(&cut, 120, inside),
                    "{case}: the clip keeps the miter"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_stretched_mask_shadow_is_kept_whole_by_clips_and_layers()
    -> Result<(), Box<dyn std::error::Error>> {
        // One opaque pixel drawn over 20 × 20: its shadow's pixels are as
        // large, so it reaches well past the caster.
        let color = Color::from_linear(0.0, 0.0, 0.0, 0.8)?;
        let shadow = Shadow::new(Length::new(0.5)?);
        let draw = move |mode: u8| -> Result<Element, Box<dyn std::error::Error>> {
            canvas(
                (100.0, 60.0),
                Box::new(move |p| {
                    let mask = MaskImage::new(1, 1, vec![255])?;
                    let rect = Rect::new(20.0, 20.0, 20.0, 20.0)?;
                    match mode {
                        0 => p.shadow_mask(&mask, rect, shadow, color),
                        1 => p.with_clip(Rect::new(45.0, 0.0, 55.0, 60.0)?, |p| {
                            p.shadow_mask(&mask, rect, shadow, color)
                        }),
                        _ => p.with_opacity(Opacity::new(0.5)?, |p| {
                            p.shadow_mask(&mask, rect, shadow, color)
                        }),
                    }
                    Ok(())
                }),
            )
        };
        let whole = render(&scene_of(draw(0)?, 100.0, 60.0, 1.0)?.1)?;
        let beyond = [45, 0, 55, 60];
        let reach = crop(&whole, 100, beyond);
        assert!(
            reach.iter().any(|v| *v < 255),
            "the shadow reaches past x = 45"
        );
        let clipped = render(&scene_of(draw(1)?, 100.0, 60.0, 1.0)?.1)?;
        assert_eq!(reach, crop(&clipped, 100, beyond));
        let layered = render(&scene_of(draw(2)?, 100.0, 60.0, 1.0)?.1)?;
        let at = |frame: &[u8], x: usize| frame[(30 * 100 + x) * 4];
        for x in 41..60 {
            assert_eq!(at(&whole, x) < 255, at(&layered, x) < 255, "x = {x}");
        }
        Ok(())
    }

    #[test]
    fn a_shaped_clip_lets_a_shadow_past_the_component_as_a_plain_clip_does()
    -> Result<(), Box<dyn std::error::Error>> {
        // The component is 100 × 20 in a 200 × 40 window; its clip is taller,
        // and the shadow reaches the clip's lower corners.
        let soft = Shadow::new(Length::new(6.0)?).with_offset(Point::new(0.0, 14.0)?);
        let black = black()?;
        let frame = |shaped: bool| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let draw: Draw = Box::new(move |p| {
                let clip = Rect::new(20.0, 0.0, 84.0, 36.0)?;
                let caster = Rect::new(40.0, 4.0, 60.0, 14.0)?;
                let shadow =
                    |p: &mut Painter| p.shadow_shape(caster, Shape::RECTANGLE, soft, black);
                if shaped {
                    p.with_shape_clip(clip, Shape::rounded(Length::new(12.0)?), shadow);
                } else {
                    p.with_clip(clip, shadow);
                }
                Ok(())
            });
            let child = Element::new("canvas", Canvas(draw, Size::new(100.0, 20.0)?));
            let root = Element::new(
                "frame",
                Container::new(Element::new("narrow", Narrow(Some(child))))
                    .background(Color::WHITE),
            );
            let scene = scene_of(root, 200.0, 40.0, 1.0)?.1;
            let layered = scene
                .commands()
                .iter()
                .any(|c| matches!(c, DrawCommand::PushLayer { clip: Some(_), .. }));
            assert_eq!(layered, shaped);
            render(&scene)
        };
        let (plain, shaped) = (frame(false)?, frame(true)?);
        // Clear of the clip's rounded corners, below the component.
        let below = [32, 20, 60, 16];
        assert!(crop(&plain, 200, below).iter().any(|v| *v < 200));
        assert!(max_difference(&crop(&plain, 200, below), &crop(&shaped, 200, below)) <= 1);
        // The clip's lower right corner is cut from the shadow.
        let corner = [102, 34, 2, 2];
        assert!(crop(&plain, 200, corner).iter().any(|v| *v < 255));
        assert!(crop(&shaped, 200, corner).iter().all(|v| *v == 255));
        Ok(())
    }

    #[test]
    fn a_layer_keeps_the_stretched_edge_of_a_magnified_fill()
    -> Result<(), Box<dyn std::error::Error>> {
        // At 32× a coverage pixel is four frame pixels wide.
        let black = black()?;
        let covered =
            |layered: bool, width: u32| -> Result<Vec<bool>, Box<dyn std::error::Error>> {
                let mut ui = crate::support::noto_runtime();
                ui.set_viewport(
                    Viewport::new(200.0, 200.0, 1.0)?
                        .with_physical(Some(pert_ui::PhysicalExtent::new(width, 200)))?,
                )?;
                let zoom = ZoomController::new(&ui);
                let canvas = Canvas(
                    Box::new(move |p| {
                        let square = Path::polygon([
                            Point::new(1.05, 1.05)?,
                            Point::new(3.15, 1.05)?,
                            Point::new(3.15, 3.15)?,
                            Point::new(1.05, 3.15)?,
                        ])?;
                        let opacity = Opacity::new(if layered { 0.9 } else { 1.0 })?;
                        p.with_opacity(opacity, |p| p.fill_path(&square, FillRule::NonZero, black))
                    }),
                    Size::new(8.0, 8.0)?,
                );
                ui.mount_tree(Element::new(
                    "view",
                    ZoomView::new([(Point::new(0.0, 0.0)?, Element::new("square", canvas))])
                        .scale_limits(ScaleLimits::new(ViewScale::MIN, ViewScale::MAX))
                        .controller(&zoom),
                ))?;
                ui.theme().set_mode(ThemeMode::Light)?;
                ui.flush(Duration::ZERO)?;
                zoom.set(ViewTransform::new(
                    ViewScale::new(32.0)?,
                    Point::new(0.0, 0.0)?,
                ))?;
                ui.flush(Duration::ZERO)?;
                let frame = render(&ui.paint()?)?;
                let background = frame[..4].to_vec();
                Ok(frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[..] != background[..])
                    .collect())
            };
        // Also in a frame twice as dense across as down.
        for width in [200, 400] {
            let (whole, layered) = (covered(false, width)?, covered(true, width)?);
            assert!(whole.iter().any(|covered| *covered));
            let cut = whole.iter().zip(&layered).filter(|(a, b)| a != b).count();
            assert_eq!(cut, 0, "pixels of the soft edge, {width} across");
        }
        Ok(())
    }

    #[test]
    fn unblurred_path_shadow_is_the_path_moved_by_the_offset()
    -> Result<(), Box<dyn std::error::Error>> {
        let points = [
            Point::new(10.0, 10.0)?,
            Point::new(60.0, 40.0)?,
            Point::new(110.0, 15.0)?,
        ];
        let moved = points.map(|p| p.offset(4.0, 6.0).unwrap());
        let style = StrokeStyle::new(Length::new(3.0)?);
        let color = Color::from_linear(0.2, 0.0, 0.4, 1.0)?;
        let shadowed = canvas(
            (130.0, 70.0),
            Box::new(move |p| {
                let shadow = Shadow::new(Length::new(0.0)?).with_offset(Point::new(4.0, 6.0)?);
                p.shadow_path(
                    &Path::polyline(points)?,
                    VectorStyle::Stroke(style),
                    shadow,
                    color,
                )
            }),
        )?;
        let stroked = canvas(
            (130.0, 70.0),
            Box::new(move |p| p.stroke_polyline(&moved, style, color)),
        )?;
        assert_eq!(
            render(&scene_of(shadowed, 130.0, 70.0, 1.0)?.1)?,
            render(&scene_of(stroked, 130.0, 70.0, 1.0)?.1)?
        );
        Ok(())
    }

    #[test]
    fn soft_path_shadow_spreads_around_the_line_and_is_cut_only_by_the_clip()
    -> Result<(), Box<dyn std::error::Error>> {
        let shadow = Shadow::new(Length::new(8.0)?).with_spread(2.0)?;
        let black = Color::from_linear(0.0, 0.0, 0.0, 1.0)?;
        for style in [
            VectorStyle::Stroke(StrokeStyle::new(Length::new(2.0)?)),
            VectorStyle::Fill(FillRule::NonZero),
        ] {
            // A line along the window's left edge: the shadow inside the
            // window is cast from both sides of it.
            let draw = move |p: &mut Painter| {
                let path = match style {
                    VectorStyle::Fill(_) => Path::polygon([
                        Point::new(-3.0, 0.0)?,
                        Point::new(1.0, 0.0)?,
                        Point::new(1.0, 80.0)?,
                        Point::new(-3.0, 80.0)?,
                    ])?,
                    _ => Path::polyline([Point::new(0.0, 0.0)?, Point::new(0.0, 80.0)?])?,
                };
                p.shadow_path(&path, style, shadow, black)
            };
            let scene = scene_of(canvas((100.0, 80.0), Box::new(draw))?, 100.0, 80.0, 1.0)?.1;
            let pixels = render(&scene)?;
            let at = |x: usize| pixels[(40 * 100 + x) * 4];
            // Darkest at the line, fading away from it, white beyond the reach.
            assert!(
                at(0) < at(4) && at(4) < at(8) && at(8) < at(12),
                "{:?}",
                [at(0), at(4), at(8), at(12)]
            );
            assert_eq!(at(30), 255);
        }
        Ok(())
    }

    #[test]
    fn turned_label_shadow_follows_the_turned_text() -> Result<(), Box<dyn std::error::Error>> {
        // A hard shadow 8 pixels to the right, in window directions whatever
        // the turn: off the glyphs, it renders identically to the turned text
        // 8 pixels to its left.
        //
        // Use a mid-luminance ink (sRGB 0.5 -> linear 0.21404114) where
        // `MaskBlend::Text`'s contrast adjustment is zero so the text's
        // `MaskBlend::Text` and the lowered hard shadow's `MaskBlend::Linear`
        // share identical alpha quantization (avoiding 1/255 edge-pixel
        // threshold divergence on dark-on-light contrast boost across fonts).
        let hard = Shadow::new(Length::new(0.0)?).with_offset(Point::new(8.0, 0.0)?);
        let neutral = Color::from_linear(0.214_041_14, 0.214_041_14, 0.214_041_14, 1.0)?;
        assert!(
            MaskBlend::Text.contrast_factor(neutral).abs() < 1e-5,
            "neutral mid-luminance ink has zero text contrast boost"
        );
        let (w, h) = (120usize, 120usize);
        let curved_body = crate::support::font::curved(|c| if c == 'T' { 620 } else { 540 });
        let curved_mono = crate::support::font::curved(|_| 600);
        let non_noto = pert_ui::FontSource::fixed(curved_body, curved_mono)?;
        for (label_name, source) in [
            ("noto", crate::support::noto_fonts()),
            ("non-noto", non_noto),
        ] {
            for turn in [
                QuarterTurn::None,
                QuarterTurn::Left,
                QuarterTurn::Half,
                QuarterTurn::Right,
            ] {
                let label = |shadowed: bool| {
                    let label = Label::new("Turned").turned(turn).color(neutral);
                    Element::new(
                        "frame",
                        Container::new(Element::new(
                            "col",
                            Column::new([Element::new(
                                "title",
                                if shadowed {
                                    label.shadow(hard, neutral)
                                } else {
                                    label
                                },
                            )]),
                        ))
                        .padding(20)
                        .background(Color::WHITE),
                    )
                };
                let shadowed = render(
                    &scene_with_fonts(label(true), w as f32, h as f32, 1.0, source.clone())?.1,
                )?;
                let plain = render(
                    &scene_with_fonts(label(false), w as f32, h as f32, 1.0, source.clone())?.1,
                )?;
                let pixel = |frame: &[u8], x: usize, y: usize| {
                    let i = (y * w + x) * 4;
                    [frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]
                };
                let mut cast = 0;
                for y in 0..h {
                    for x in 8..w {
                        if pixel(&plain, x, y) != [255, 255, 255, 255] {
                            continue;
                        }
                        let expected = pixel(&plain, x - 8, y);
                        assert_eq!(
                            pixel(&shadowed, x, y),
                            expected,
                            "{label_name} {turn:?} at ({x}, {y})"
                        );
                        cast += usize::from(expected != [255, 255, 255, 255]);
                    }
                }
                assert!(
                    cast > 20,
                    "{label_name} {turn:?}: the shadow shows beside the text"
                );
            }
        }
        Ok(())
    }
}
