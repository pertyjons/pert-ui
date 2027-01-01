use crate::{
    ArrangeContext, Color, Component, ComponentDetails, DisplayList, DrawCommand, DrawError,
    Element, FontSource, Invalidation, Opacity, OriginRun, PaintOrigins, PaintPart, Painter,
    ReadSignal, Rect, Runtime, RuntimeError, SemanticRole, Semantics, Size, SurfaceKind,
    UpdateContext, Viewport,
};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    rc::Rc,
    time::Duration,
};

type Outcome = Result<(), Box<dyn Error>>;
type Draw = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

/// Draws with closures, and places its children where they are told.
struct Scene {
    below: Draw,
    above: Draw,
    children: Vec<Element>,
    places: Vec<Rect>,
    follows: Option<ReadSignal<f32>>,
    opacity: Opacity,
    role: Option<SemanticRole>,
    surface: Option<SurfaceKind>,
    /// How often it was painted and inspected.
    calls: Rc<(Cell<usize>, Cell<usize>)>,
}

impl Scene {
    fn new(below: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static) -> Self {
        Self {
            below: Box::new(below),
            above: Box::new(|_| Ok(())),
            children: Vec::new(),
            places: Vec::new(),
            follows: None,
            opacity: Opacity::OPAQUE,
            role: None,
            surface: None,
            calls: Rc::default(),
        }
    }
    fn above(mut self, above: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static) -> Self {
        self.above = Box::new(above);
        self
    }
    fn child(mut self, key: &str, child: Self, place: Rect) -> Self {
        self.children.push(Element::new(key, child));
        self.places.push(place);
        self
    }
}

impl Component for Scene {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(signal) = &self.follows {
            cx.read_paint(signal)?;
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.role = next.role;
        None
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
        self.surface
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        for (index, place) in self.places.iter().enumerate() {
            cx.place(index, *place)?;
        }
        Ok(())
    }
    fn opacity(&self) -> Opacity {
        self.opacity
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        self.calls.0.set(self.calls.0.get() + 1);
        (self.below)(painter)
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.above)(painter)
    }
    fn inspect(&self) -> ComponentDetails {
        self.calls.1.set(self.calls.1.get() + 1);
        ComponentDetails {
            semantics: self.role.map(Semantics::new),
            ..ComponentDetails::default()
        }
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(x, y, width, height).unwrap()
}
fn fill(p: &mut Painter, area: Rect) {
    p.fill_rect(area, Color::ACCENT);
}

/// A runtime with `scene` in a window 100 wide and high.
fn mounted(scene: Scene) -> Result<Runtime, Box<dyn Error>> {
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new("root", scene))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui)
}

/// The number of a component with a key.
fn id(ui: &Runtime, key: &str) -> u64 {
    let snapshot = ui.inspect();
    let mut found = snapshot.components.iter().filter(|c| c.key == key);
    found.next().unwrap().id
}

/// The commands that draw, each with its run and its whole rectangle.
fn draws<'a>(
    scene: &'a DisplayList,
    origins: &PaintOrigins,
) -> Vec<(&'a DrawCommand, OriginRun, Option<Rect>)> {
    let commands: Vec<_> = scene
        .commands()
        .iter()
        .filter(|command| {
            !matches!(
                command,
                DrawCommand::PushLayer { .. } | DrawCommand::PopLayer
            )
        })
        .collect();
    let runs = origins.runs().iter();
    let runs: Vec<_> = runs
        .flat_map(|run| std::iter::repeat_n(*run, run.count as usize))
        .collect();
    assert_eq!(commands.len(), runs.len(), "the runs cover every drawing");
    let whole = |index| origins.unclipped_rect(index);
    let all = commands.into_iter().zip(runs).enumerate();
    all.map(|(index, (command, run))| (command, run, whole(index)))
        .collect()
}

fn parts(scene: &DisplayList, origins: &PaintOrigins) -> Vec<Option<PaintPart>> {
    let draws = draws(scene, origins);
    draws.into_iter().map(|(_, run, _)| run.part).collect()
}

#[test]
fn the_innermost_part_wins_and_a_part_ends_with_its_drawing() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let mut ui = mounted(
        Scene::new(move |p| {
            fill(p, area);
            p.with_part(PaintPart::Frame, |p| {
                p.with_part(PaintPart::Track, |p| fill(p, area));
                fill(p, area);
                p.with_part(PaintPart::Handle, |_| ());
                fill(p, area);
                // A part that failed does not stay.
                let failed: Result<(), ()> = p.with_part(PaintPart::Fill, |_| Err(()));
                assert!(failed.is_err());
                fill(p, area);
            });
            fill(p, area);
            Ok(())
        })
        .above(move |p| {
            fill(p, area);
            p.with_part(PaintPart::Frame, |p| fill(p, area));
            Ok(())
        }),
    )?;
    let (scene, origins) = ui.paint_attributed()?;
    let component_id = id(&ui, "root");
    let run = |part, foreground, count| OriginRun {
        component_id,
        part,
        foreground,
        count,
    };
    assert_eq!(
        origins.runs(),
        [
            run(None, false, 1),
            run(Some(PaintPart::Track), false, 1),
            run(Some(PaintPart::Frame), false, 3),
            run(None, false, 1),
            run(None, true, 1),
            run(Some(PaintPart::Frame), true, 1),
        ]
    );
    assert_eq!(scene, ui.paint()?);
    Ok(())
}

#[test]
fn a_panic_inside_a_part_restores_the_part_around_it() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let mut ui = mounted(Scene::new(move |p| {
        p.with_part(PaintPart::Frame, |p| {
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                p.with_part(PaintPart::Handle, |p| {
                    fill(p, area);
                    std::panic::resume_unwind(Box::new(()));
                });
            }));
            assert!(caught.is_err());
            fill(p, area);
        });
        Ok(())
    }))?;
    let (scene, origins) = ui.paint_attributed()?;
    let expected = [Some(PaintPart::Handle), Some(PaintPart::Frame)];
    assert_eq!(parts(&scene, &origins), expected);
    Ok(())
}

#[test]
fn layers_and_discarded_drawing_shift_no_count() -> Outcome {
    let area = rect(0.0, 0.0, 40.0, 20.0);
    let clip = rect(10.0, 0.0, 10.0, 20.0);
    let mut ui = mounted(Scene::new(move |p| {
        fill(p, area);
        p.with_part(PaintPart::Track, |p| -> Result<(), DrawError> {
            p.with_opacity(Opacity::TRANSPARENT, |p| {
                p.with_clip(clip, |p| {
                    p.with_part(PaintPart::Handle, |p| fill(p, area));
                });
            });
            p.with_opacity(Opacity::new(0.5)?, |p| {
                fill(p, area);
                p.with_clip(clip, |p| {
                    p.with_part(PaintPart::Fill, |p| fill(p, area));
                });
            });
            // Nothing is left of it, so it is no command.
            p.with_clip(rect(0.0, 50.0, 5.0, 5.0), |p| fill(p, area));
            fill(p, area);
            Ok(())
        })
    }))?;
    let (scene, origins) = ui.paint_attributed()?;
    let layers = scene.commands().iter();
    let layers = layers.filter(|command| matches!(command, DrawCommand::PushLayer { .. }));
    assert_eq!(layers.count(), 1);
    let (track, fill) = (Some(PaintPart::Track), Some(PaintPart::Fill));
    assert_eq!(parts(&scene, &origins), [None, track, fill, track]);
    assert_eq!(origins.unclipped_rects(), [(2, area)]);
    assert_eq!(scene, ui.paint()?);
    Ok(())
}

#[test]
fn children_that_a_shaped_clip_hides_take_their_origins_with_them() -> Outcome {
    let whole = rect(0.0, 0.0, 100.0, 100.0);
    // Two fills outside the clip's box, one of them cut by the window.
    let rim = Scene::new(|p| {
        p.with_part(PaintPart::Handle, |p| {
            fill(p, rect(0.0, 0.0, 200.0, 2.0));
            fill(p, rect(0.0, 0.0, 10.0, 2.0));
        });
        Ok(())
    });
    let frame = Scene::new(move |p| {
        fill(p, whole);
        let shape = crate::Shape::rounded(crate::Length::from(8));
        let clip = crate::LayerClip::new(rect(20.0, 20.0, 60.0, 60.0), shape);
        p.clip_children_shape(clip);
        Ok(())
    });
    let frame = frame
        .above(move |p| {
            p.with_clip(rect(0.0, 0.0, 5.0, 5.0), |p| fill(p, whole));
            Ok(())
        })
        .child("rim", rim, rect(0.0, 0.0, 100.0, 5.0));
    let mut ui = mounted(frame)?;
    let (scene, origins) = ui.paint_attributed()?;
    let root = id(&ui, "root");
    let runs: Vec<_> = origins
        .runs()
        .iter()
        .map(|run| (run.component_id, run.foreground, run.count))
        .collect();
    assert_eq!(runs, [(root, false, 1), (root, true, 1)]);
    assert_eq!(draws(&scene, &origins).len(), 2);
    assert_eq!(origins.unclipped_rects(), [(1, whole)]);
    Ok(())
}

#[test]
fn whole_rectangles_survive_the_own_clip_and_an_ancestors() -> Outcome {
    let whole = rect(0.0, 0.0, 30.0, 10.0);
    // The child hangs out of its parent's right edge.
    let child = Scene::new(move |p| {
        // The own clip, and then the parent's as well.
        p.with_clip(rect(2.0, 0.0, 26.0, 10.0), |p| fill(p, whole));
        // The parent's alone.
        fill(p, whole);
        // Neither.
        fill(p, rect(0.0, 0.0, 5.0, 10.0));
        // A clip around all of it cuts nothing.
        p.with_clip(whole, |p| fill(p, rect(0.0, 0.0, 5.0, 10.0)));
        Ok(())
    });
    let parent = Scene::new(|_| Ok(())).child("child", child, rect(20.0, 5.0, 30.0, 10.0));
    let root = Scene::new(|_| Ok(())).child("parent", parent, rect(10.0, 10.0, 40.0, 40.0));
    let mut ui = mounted(root)?;
    let (scene, origins) = ui.paint_attributed()?;
    let placed = rect(30.0, 15.0, 30.0, 10.0);
    assert_eq!(origins.unclipped_rects(), [(0, placed), (1, placed)]);
    let left: Vec<_> = scene
        .commands()
        .iter()
        .map(|command| match command {
            DrawCommand::FillRect { rect, .. } => rect.values(),
            _ => panic!("{command:?}"),
        })
        .collect();
    assert_eq!(left[0], [32.0, 15.0, 18.0, 10.0]);
    assert_eq!(left[1], [30.0, 15.0, 20.0, 10.0]);
    assert_eq!(scene, ui.paint()?);
    Ok(())
}

#[test]
fn drawing_recorded_without_parts_is_recorded_again_once() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let marked = move || {
        Scene::new(move |p| {
            p.with_part(PaintPart::Frame, |p| fill(p, area));
            Ok(())
        })
    };
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let value = ui.signal(0.0_f32);
    let (mut still, mut moving) = (marked(), marked());
    moving.follows = Some(value.read_only());
    still.role = Some(SemanticRole::Button);
    let calls = (still.calls.clone(), moving.calls.clone());
    let painted = || (calls.0.0.get(), calls.1.0.get());
    ui.mount_tree(Element::new("still", still))?;
    ui.mount_tree(Element::new("moving", moving))?;
    ui.flush(Duration::ZERO)?;

    let plain = ui.paint()?;
    assert_eq!(painted(), (1, 1));
    // Turned on: both lack their parts.
    let (scene, first) = ui.paint_attributed()?;
    assert_eq!(painted(), (2, 2));
    assert_eq!(scene, plain);
    assert_eq!(parts(&scene, &first), [Some(PaintPart::Frame); 2]);
    // Retained from then on, also through an ordinary paint.
    assert_eq!(ui.paint_attributed()?.1, first);
    assert_eq!(ui.paint()?, plain);
    assert_eq!(ui.paint_attributed()?.1, first);
    assert_eq!(painted(), (2, 2));
    // What an ordinary paint recorded in between lacks them again.
    value.set(1.0)?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    assert_eq!(painted(), (2, 3));
    assert!(!ui.needs_paint());
    assert_eq!(ui.paint_attributed()?.1, first);
    assert_eq!(painted(), (2, 4));
    Ok(())
}

#[test]
fn a_failed_recording_leaves_the_scene_as_it_was() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let fails = Rc::new(Cell::new(false));
    let failing = fails.clone();
    let mut ui = mounted(Scene::new(move |p| {
        p.with_part(PaintPart::Frame, |p| fill(p, area));
        if failing.get() {
            return Err(DrawError::Scene(crate::SceneError::CoverageTooLarge));
        }
        Ok(())
    }))?;
    let plain = ui.paint()?;
    fails.set(true);
    assert!(ui.paint_attributed().is_err());
    fails.set(false);
    let (scene, origins) = ui.paint_attributed()?;
    assert_eq!(scene, plain);
    assert_eq!(parts(&scene, &origins), [Some(PaintPart::Frame)]);
    Ok(())
}

#[test]
fn a_component_that_shows_nothing_is_presented_and_named_by_no_run() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let drawn = move || {
        Scene::new(move |p| {
            fill(p, area);
            Ok(())
        })
    };
    let mut faded = drawn().child("inside", drawn(), area);
    faded.opacity = Opacity::TRANSPARENT;
    let root = drawn()
        .child("seen", drawn(), area)
        .child("outside", drawn(), rect(0.0, 200.0, 10.0, 10.0))
        .child("faded", faded, area);
    let mut ui = mounted(root)?;
    let (scene, origins) = ui.paint_attributed()?;
    let drawn: Vec<_> = draws(&scene, &origins)
        .into_iter()
        .map(|(_, run, _)| run.component_id)
        .collect();
    assert_eq!(drawn, [id(&ui, "root"), id(&ui, "seen")]);
    let outside = origins.component(id(&ui, "outside")).unwrap();
    assert_eq!(outside.bounds, rect(0.0, 200.0, 10.0, 10.0));
    assert_eq!(origins.components().len(), 5);
    assert_eq!(origins.component(u64::MAX), None);
    Ok(())
}

#[test]
fn the_snapshot_tells_places_parents_roles_and_surfaces() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let draw = move |p: &mut Painter| {
        fill(p, area);
        Ok(())
    };
    let mut button = Scene::new(draw);
    button.role = Some(SemanticRole::Button);
    let popup = Scene::new(draw).child("button", button, rect(2.0, 2.0, 10.0, 10.0));
    let mut owner = Scene::new(draw).child("popup", popup, rect(0.0, 20.0, 30.0, 30.0));
    owner.surface = Some(SurfaceKind::Popover);
    let mut ui = mounted(Scene::new(draw).child("owner", owner, rect(10.0, 10.0, 20.0, 20.0)))?;
    let (_, origins) = ui.paint_attributed()?;
    let inspected = ui.inspect();
    assert_eq!(origins.components().len(), inspected.components.len());
    for component in &inspected.components {
        let found = origins.component(component.id).unwrap();
        assert_eq!(found.presentation_parent, component.presentation_parent);
        let bounds = component.details.box_model.border_box;
        assert_eq!(Some(found.bounds.values()), bounds);
        let semantics = component.details.semantics.as_ref();
        assert_eq!(found.role, semantics.map(|semantics| semantics.role));
        let surface = (component.key == "popup").then_some(SurfaceKind::Popover);
        assert_eq!(found.surface, surface, "{}", component.key);
    }
    Ok(())
}

#[test]
fn a_role_is_asked_for_once_and_again_after_a_change() -> Outcome {
    let root = Scene::new(|_| Ok(()));
    let calls = root.calls.clone();
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let mut parent = Scene::new(|_| Ok(()));
    parent.children.push(Element::new("child", root));
    parent.places.push(rect(0.0, 0.0, 10.0, 10.0));
    let parent = ui.mount_tree(Element::new("parent", parent))?;
    ui.flush(Duration::ZERO)?;
    let before = calls.1.get();
    ui.paint_attributed()?;
    let (_, origins) = ui.paint_attributed()?;
    assert_eq!(calls.1.get(), before + 1);
    let child = id(&ui, "child");
    assert_eq!(origins.component(child).unwrap().role, None);

    // A description that asks for no new layout or drawing still counts.
    let mut next = Scene::new(|_| Ok(()));
    next.role = Some(SemanticRole::Slider);
    ui.reconcile_children(&parent, vec![Element::new("child", next)])?;
    ui.flush(Duration::ZERO)?;
    let (_, origins) = ui.paint_attributed()?;
    let role = origins.component(child).unwrap().role;
    assert_eq!(role, Some(SemanticRole::Slider));
    Ok(())
}

/// Is a button when it is narrow and a slider when it is wide.
struct Adaptive(Cell<f32>);
impl Component for Adaptive {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.0.set(size.width());
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let role = if self.0.get() > 150.0 {
            SemanticRole::Slider
        } else {
            SemanticRole::Button
        };
        ComponentDetails {
            semantics: Some(Semantics::new(role)),
            ..ComponentDetails::default()
        }
    }
}

#[test]
fn a_role_that_follows_the_size_is_asked_for_after_a_layout() -> Outcome {
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.mount_tree(Element::new("adaptive", Adaptive(Cell::new(0.0))))?;
    for (width, role) in [(100.0, SemanticRole::Button), (200.0, SemanticRole::Slider)] {
        ui.set_viewport(Viewport::new(width, 100.0, 1.0)?)?;
        ui.flush(Duration::ZERO)?;
        let (_, origins) = ui.paint_attributed()?;
        assert_eq!(origins.components()[0].role, Some(role));
    }
    Ok(())
}

/// Shows its child twice as large.
struct Magnified;
impl Component for Magnified {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn child_transform(&self) -> crate::ViewTransform {
        crate::ViewTransform::new(crate::ViewScale::new(2.0).unwrap(), crate::Point::default())
    }
}

#[test]
fn a_rectangle_beyond_the_window_coordinates_fails_no_scene() -> Outcome {
    let huge = rect(0.0, 0.0, f32::MAX, 10.0);
    let canvas = Scene::new(move |p| {
        p.with_clip(rect(0.0, 0.0, 10.0, 10.0), |p| fill(p, huge));
        Ok(())
    });
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let view = ui.mount_tree(Element::new("view", Magnified))?;
    ui.reconcile_children(&view, vec![Element::new("canvas", canvas)])?;
    ui.flush(Duration::ZERO)?;
    let plain = ui.paint()?;
    let (scene, origins) = ui.paint_attributed()?;
    assert_eq!(scene, plain);
    assert_eq!(draws(&scene, &origins).len(), 1);
    assert_eq!(origins.unclipped_rects(), []);
    Ok(())
}

#[test]
fn origins_follow_reordered_removed_and_returning_components() -> Outcome {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let places = vec![area, rect(10.0, 0.0, 10.0, 10.0)];
    let item = move |key: &str| {
        Element::new(
            key,
            Scene::new(move |p| {
                fill(p, area);
                Ok(())
            }),
        )
    };
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let list = Rc::new(RefCell::new(places));
    struct List(Rc<RefCell<Vec<Rect>>>);
    impl Component for List {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            for index in 0..cx.len() {
                cx.place(index, self.0.borrow()[index])?;
            }
            Ok(())
        }
    }
    let root = ui.mount_tree(Element::new("list", List(list)))?;
    let mut shown = |keys: &[&str]| -> Result<(Vec<u64>, Vec<u64>), Box<dyn Error>> {
        ui.reconcile_children(&root, keys.iter().map(|key| item(key)).collect())?;
        ui.flush(Duration::ZERO)?;
        let (_, origins) = ui.paint_attributed()?;
        let drawn = origins.runs().iter().map(|run| run.component_id);
        Ok((
            drawn.collect(),
            keys.iter().map(|key| id(&ui, key)).collect(),
        ))
    };
    let (drawn, first) = shown(&["a", "b"])?;
    assert_eq!(drawn, first);
    let (drawn, ids) = shown(&["b", "a"])?;
    assert_eq!(drawn, ids);
    assert_eq!(ids, [first[1], first[0]]);
    let (drawn, ids) = shown(&["b"])?;
    assert_eq!(drawn, ids);
    let (drawn, ids) = shown(&["a", "b"])?;
    assert_eq!(drawn, ids);
    assert_ne!(ids[0], first[0], "a new component has a number of its own");
    Ok(())
}

#[test]
fn widget_id_matches_presented_component_and_inspection() -> Result<(), Box<dyn Error>> {
    struct Focusable;
    impl Component for Focusable {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn focusable(&self) -> bool {
            true
        }
    }

    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 40.0, 1.0)?)?;
    let widget = ui.mount_tree(Element::new("focusable", Focusable))?;
    ui.flush(Duration::ZERO)?;
    ui.focus(&widget)?;
    ui.flush(Duration::ZERO)?;
    let focused = ui.focused().ok_or("expected focused widget")?;
    assert_eq!(focused.id(), widget.id());

    let (_, origins) = ui.paint_attributed()?;
    let presented = origins
        .component(focused.id())
        .ok_or("focused widget must be in PaintOrigins")?;
    assert_eq!(presented.id, widget.id());
    assert_eq!(id(&ui, "focusable"), widget.id());

    ui.unmount(&widget)?;
    let replacement = ui.mount_tree(Element::new("focusable", Focusable))?;
    assert_ne!(replacement.id(), widget.id());
    Ok(())
}

#[test]
fn origins_can_be_shared_between_threads() {
    fn shared<T: Clone + std::fmt::Debug + PartialEq + Send + Sync + 'static>() {}
    shared::<PaintOrigins>();
}
