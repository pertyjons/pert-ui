use super::*;
use crate::{
    ColorRole, Component, Constraints, DrawCommand, MeasureContext, Palette, RuntimeError, Size,
    UpdateContext, Viewport,
};
use crate::{FrameMapping, Inner, PreparedShape, ShapeParameters};
use std::time::Duration;

struct FocusRingScene;

impl Component for FocusRingScene {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(
        &self,
        _: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            available.width().unwrap_or(0.0),
            available.height().unwrap_or(0.0),
        )?)
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.focus_ring(
            Rect::new(10.5, 3.0, 100.0, 30.0)?,
            Shape::rounded(Length::new(4.0)?),
        )
    }
}

/// The absolute frame edges of a prepared rectangle's outer boundary and
/// of the area inside its border.
fn bands(
    geometry: &ShapeGeometry,
    border: &Border,
    mapping: &FrameMapping,
) -> Result<([f32; 4], [f32; 4]), Box<dyn std::error::Error>> {
    let prepared =
        PreparedShape::new(geometry, Some(border), None, mapping)?.ok_or("nothing drawn")?;
    let ShapeParameters::Rect {
        outer,
        inner: Inner::Area(inner),
    } = prepared.parameters()
    else {
        return Err("the band has no inner area".into());
    };
    let [x, y, ..] = prepared.span();
    let absolute = |edges: [f32; 4]| {
        [
            edges[0] + x as f32,
            edges[1] + y as f32,
            edges[2] + x as f32,
            edges[3] + y as f32,
        ]
    };
    Ok((absolute(outer.edges()), absolute(inner.edges())))
}

#[test]
fn invalid_fields_keep_one_error_border_that_thickens_on_focus()
-> Result<(), Box<dyn std::error::Error>> {
    struct InvalidFields;
    impl Component for InvalidFields {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(120., 40.)?)
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            for (x, focused) in [(0., false), (60., true)] {
                p.field_frame(
                    Rect::new(x, 0., 60., 40.)?,
                    crate::ControlState::new().invalid(true).focused(focused),
                )?;
            }
            Ok(())
        }
    }
    let mut ui = crate::Runtime::with_fonts(crate::FontSource::none());
    ui.set_viewport(Viewport::new(120., 40., 1.)?)?;
    ui.mount_tree(crate::Element::new("fields", InvalidFields))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let borders: Vec<_> = scene
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::DrawShape {
                border: Some(b), ..
            } => Some((b.paint(), b.width().get())),
            _ => None,
        })
        .collect();
    let error = Paint::Solid(Palette::dark().color(ColorRole::Error));
    assert_eq!(borders, [(error, 1.), (error, 2.)]);
    Ok(())
}

#[test]
fn focus_is_one_stroke_on_every_side_at_any_zoom() -> Result<(), Box<dyn std::error::Error>> {
    let palette = Palette::dark();
    let ring = Paint::Solid(palette.color(ColorRole::FocusRing));
    for scale in [0.23, 0.69, 0.75, 0.99, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
        let mut ui = crate::text::fonts::test_runtime();
        let viewport = Viewport::new(120.0, 50.0, scale)?;
        ui.set_viewport(viewport)?;
        ui.mount_tree(crate::Element::new("ring", FocusRingScene))?;
        ui.flush(Duration::ZERO)?;
        let scene = ui.paint()?;
        let extent = viewport.frame_extent();
        let mapping = FrameMapping::new(extent.width(), extent.height(), viewport)?;
        let [
            DrawCommand::DrawShape {
                geometry: outer,
                fill: None,
                border: Some(outer_border),
                ..
            },
        ] = scene.commands()
        else {
            return Err(format!("unexpected commands at scale {scale}").into());
        };
        assert_eq!(outer_border.paint(), ring, "scale {scale}");
        let (outer, inner) = bands(outer, outer_border, &mapping)?;
        for side in 0..4 {
            let width = (inner[side] - outer[side]).abs();
            assert!(
                width >= 1.0 && width.fract() == 0.0,
                "side {side} is {width} pixels at scale {scale}"
            );
        }
        assert_eq!(inner[0] - outer[0], outer[2] - inner[2], "scale {scale}");
        assert_eq!(inner[1] - outer[1], outer[3] - inner[3], "scale {scale}");
    }
    Ok(())
}

#[test]
fn a_zero_focus_width_draws_no_ring_at_all() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(Viewport::new(120.0, 50.0, 1.0)?)?;
    let metrics = ui
        .theme()
        .metrics(crate::Density::Standard)?
        .with_metric(crate::MetricRole::FocusWidth, Length::ZERO)?;
    ui.theme().set_metrics(crate::Density::Standard, metrics)?;
    ui.mount_tree(crate::Element::new("ring", FocusRingScene))?;
    ui.flush(Duration::ZERO)?;
    assert!(ui.paint()?.commands().is_empty());
    Ok(())
}

/// A scene that paints whatever its closure draws.
type Paints = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;
struct Drawn(Paints);

impl Component for Drawn {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(
        &self,
        _: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            available.width().unwrap_or(0.0),
            available.height().unwrap_or(0.0),
        )?)
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.0)(painter)
    }
}

fn drawn(
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<crate::DisplayList, Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    ui.mount_tree(crate::Element::new("scene", Drawn(Box::new(paint))))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui.paint()?)
}

fn shape_commands(scene: &crate::DisplayList) -> usize {
    scene
        .commands()
        .iter()
        .filter(|command| matches!(command, DrawCommand::DrawShape { .. }))
        .count()
}

#[test]
fn draw_shape_is_one_command_without_coverage() -> Result<(), Box<dyn std::error::Error>> {
    let scene = drawn(|p| {
        let rect = Rect::new(10.0, 10.0, 100.0, 40.0)?;
        let shape = Shape::rounded(Length::new(8.0)?);
        let color = p.color(ColorRole::Primary);
        p.draw_shape(
            rect,
            shape,
            ShapeStyle::fill(color).with_border(Length::new(2.0)?, color),
        )?;
        // Nothing to draw: no area, no paint, or only a zero-width border.
        p.draw_shape(
            Rect::new(10.0, 10.0, 0.0, 40.0)?,
            shape,
            ShapeStyle::fill(color),
        )?;
        p.draw_shape(rect, shape, ShapeStyle::border(Length::new(0.0)?, color))
    })?;
    let [
        DrawCommand::DrawShape {
            geometry,
            fill,
            border,
            clip,
            ..
        },
    ] = scene.commands()
    else {
        return Err(format!("{:?}", scene.commands()).into());
    };
    assert!(matches!(geometry, ShapeGeometry::Rect { .. }));
    assert!(fill.is_some() && border.is_some_and(|border| border.width().get() == 2.0));
    // Composition gives the command its component's clip.
    assert_eq!(clip.map(Rect::values), Some([0.0, 0.0, 200.0, 100.0]));
    assert!(scene.masks().is_empty() && scene.images().is_empty());
    Ok(())
}

#[test]
fn every_shape_method_records_shape_commands_only() -> Result<(), Box<dyn std::error::Error>> {
    let scene = drawn(|p: &mut Painter| -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        let rect = Rect::new(10.0, 10.0, 100.0, 40.0)?;
        p.fill_shape(rect, Shape::rounded(Length::new(8.0)?), color)?;
        p.stroke_shape(
            rect,
            Shape::rounded_top(Length::new(8.0)?),
            Length::new(1.0)?,
            color,
        )?;
        p.stroke_shape(rect, Shape::RECTANGLE, Length::new(1.0)?, color)?;
        p.focus_ring(rect, Shape::cut_top_right(Length::new(6.0)?))?;
        p.stroke_arc(
            Point::new(150.0, 50.0)?,
            Length::new(20.0)?,
            0.0,
            200.0,
            Length::new(3.0)?,
            color,
        )?;
        p.fill_triangle(
            [
                Point::new(1.0, 60.0)?,
                Point::new(9.0, 60.0)?,
                Point::new(5.0, 70.0)?,
            ],
            color,
        )
    })?;
    // One command per call, including focus.
    assert_eq!(scene.commands().len(), 6);
    assert_eq!(shape_commands(&scene), 6);
    assert!(scene.masks().is_empty() && scene.images().is_empty());
    // A fill without corners stays a solid rectangle, and zero strokes,
    // empty arcs and collinear triangles draw nothing.
    let plain = drawn(|p| {
        let color = p.color(ColorRole::Primary);
        let rect = Rect::new(1.0, 1.0, 5.0, 5.0)?;
        p.fill_shape(rect, Shape::RECTANGLE, color)?;
        p.fill_shape(rect, Shape::rounded(Length::new(0.0)?), color)?;
        p.stroke_shape(
            rect,
            Shape::rounded(Length::new(2.0)?),
            Length::new(0.0)?,
            color,
        )?;
        p.stroke_shape(
            Rect::new(1.0, 1.0, 0.0, 5.0)?,
            Shape::RECTANGLE,
            Length::new(1.0)?,
            color,
        )?;
        p.stroke_arc(
            Point::new(50.0, 50.0)?,
            Length::new(20.0)?,
            0.0,
            0.0,
            Length::new(3.0)?,
            color,
        )?;
        p.stroke_arc(
            Point::new(50.0, 50.0)?,
            Length::new(20.0)?,
            0.0,
            90.0,
            Length::new(0.0)?,
            color,
        )?;
        p.fill_triangle(
            [
                Point::new(1.0, 1.0)?,
                Point::new(2.0, 2.0)?,
                Point::new(3.0, 3.0)?,
            ],
            color,
        )?;
        // Collinear points draw nothing even where their bounds are
        // not representable; other points with such bounds are refused.
        p.fill_triangle(
            [
                Point::new(-f32::MAX, 0.0)?,
                Point::new(0.0, 0.0)?,
                Point::new(f32::MAX, 0.0)?,
            ],
            color,
        )?;
        assert!(
            p.fill_triangle(
                [
                    Point::new(-f32::MAX, 0.0)?,
                    Point::new(0.0, 1.0)?,
                    Point::new(f32::MAX, 0.0)?,
                ],
                color,
            )
            .is_err()
        );
        Ok(())
    })?;
    assert!(matches!(
        plain.commands(),
        [DrawCommand::FillRect { .. }, DrawCommand::FillRect { .. }]
    ));
    Ok(())
}

#[test]
fn a_shape_the_clip_removes_costs_no_command() -> Result<(), Box<dyn std::error::Error>> {
    let scene = drawn(|p| {
        let color = p.color(ColorRole::Primary);
        let round = Shape::rounded(Length::new(4.0)?);
        let arc = |p: &mut Painter, x: f32| {
            p.stroke_arc(
                Point::new(x, 20.0)?,
                Length::new(8.0)?,
                0.0,
                360.0,
                Length::new(4.0)?,
                color,
            )
        };
        p.with_clip(Rect::new(100.0, 0.0, 50.0, 50.0)?, |p| {
            // Outside the clip, and touching it from outside: dropped.
            p.fill_shape(Rect::new(10.0, 10.0, 40.0, 20.0)?, round, color)?;
            p.fill_shape(Rect::new(60.0, 10.0, 40.0, 20.0)?, round, color)?;
            arc(p, 60.0)?;
            // Reaching into it, and an arc whose antialiasing may: kept.
            p.fill_shape(Rect::new(61.0, 10.0, 40.0, 20.0)?, round, color)?;
            arc(p, 89.5)
        })
    })?;
    assert_eq!(shape_commands(&scene), 2);
    assert_eq!(scene.commands().len(), 2);
    Ok(())
}

#[test]
fn an_oversized_top_radius_follows_the_overlap_rule() -> Result<(), Box<dyn std::error::Error>> {
    // On a 100×20 rectangle a top radius of 15 fits by the overlap rule;
    // it is not clamped to half the smaller side.
    let scene = drawn(|p| {
        let color = p.color(ColorRole::Primary);
        p.fill_shape(
            Rect::new(10.0, 10.0, 100.0, 20.0)?,
            Shape::rounded_top(Length::new(15.0)?),
            color,
        )
    })?;
    let [DrawCommand::DrawShape { geometry, .. }] = scene.commands() else {
        return Err("not one shape".into());
    };
    let mapping = FrameMapping::new(200, 100, scene.viewport())?;
    let prepared = PreparedShape::new(geometry, None, None, &mapping)?.ok_or("nothing")?;
    let ShapeParameters::Rect { outer, .. } = prepared.parameters() else {
        return Err("not a rectangle".into());
    };
    assert_eq!(outer.corners()[0].size(), 15.0);
    Ok(())
}

#[test]
fn composition_places_and_scales_a_shape() -> Result<(), Box<dyn std::error::Error>> {
    let length = |value: f32| Length::new(value);
    let rect = ShapeGeometry::Rect {
        rect: Rect::new(2.0, 3.0, 10.0, 20.0)?,
        shape: Shape::rounded(length(4.0)?),
    };
    // A component at (100, 50) under a view scale of 2.
    let Some(ShapeGeometry::Rect {
        rect: placed,
        shape,
    }) = rect.placed((100.0, 50.0), 2.0)?
    else {
        return Err("not a rectangle".into());
    };
    assert_eq!(placed.values(), [104.0, 56.0, 20.0, 40.0]);
    assert_eq!(shape, Shape::rounded(length(8.0)?));
    let arc = ShapeGeometry::Arc(ArcGeometry::new(
        Point::new(5.0, 6.0)?,
        length(10.0)?,
        30.0,
        90.0,
        length(2.0)?,
    )?);
    let Some(ShapeGeometry::Arc(placed)) = arc.placed((100.0, 50.0), 2.0)? else {
        return Err("not an arc".into());
    };
    assert_eq!(
        (placed.center(), placed.radius(), placed.width()),
        (Point::new(110.0, 62.0)?, length(20.0)?, length(4.0)?)
    );
    assert_eq!(
        (placed.start_degrees(), placed.sweep_degrees()),
        (30.0, 90.0)
    );
    let triangle = ShapeGeometry::Triangle(
        TriangleGeometry::new([
            Point::new(0.0, 0.0)?,
            Point::new(4.0, 0.0)?,
            Point::new(0.0, 4.0)?,
        ])
        .ok_or("degenerate")?,
    );
    let Some(ShapeGeometry::Triangle(placed)) = triangle.placed((100.0, 50.0), 2.0)? else {
        return Err("not a triangle".into());
    };
    assert_eq!(placed.vertices()[1], Point::new(108.0, 50.0)?);
    // The border scales with the view too.
    let border = Border::new(length(1.5)?, Paint::Solid(Color::WHITE)).scaled(2.0)?;
    assert_eq!(border.width(), length(3.0)?);
    Ok(())
}

/// A 40×40 component that draws one bordered shape, in `paint` or in
/// `paint_foreground`.
struct Tile {
    foreground: bool,
    /// How many times the tile was painted.
    paints: std::rc::Rc<std::cell::Cell<u32>>,
}

impl Tile {
    fn draw(p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        p.draw_shape(
            Rect::new(2.0, 3.0, 10.0, 20.0)?,
            Shape::rounded(Length::new(4.0)?),
            ShapeStyle::fill(color).with_border(Length::new(1.5)?, color),
        )?;
        p.fill_shape(
            Rect::new(20.0, 3.0, 10.0, 20.0)?,
            Shape::rounded(Length::new(4.0)?),
            color,
        )
    }
}

impl Component for Tile {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(40.0, 40.0)?)
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        self.paints.set(self.paints.get() + 1);
        if self.foreground {
            Ok(())
        } else {
            Self::draw(painter)
        }
    }

    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if self.foreground {
            Self::draw(painter)
        } else {
            Ok(())
        }
    }
}

#[test]
fn foreground_drawing_records_shapes_too() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(crate::Element::new(
        "tile",
        Tile {
            foreground: true,
            paints: Default::default(),
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(shape_commands(&scene), 2);
    assert!(scene.masks().is_empty());
    Ok(())
}
