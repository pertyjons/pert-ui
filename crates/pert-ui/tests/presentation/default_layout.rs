//! Shared geometry must survive changes of composition, theme and scale.
use pert_ui::*;
type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn short_grid_cells_center_like_row_without_stretching_the_label() -> Result {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        for scale in [0.75, 1., 1.25, 1.5, 2.] {
            let mut ui = crate::support::noto_runtime();
            ui.theme().set_density(density)?;
            ui.set_viewport(Viewport::new(420., 220., scale)?)?;
            let pair = || {
                [
                    Label::new("Ångström gjy").key("title"),
                    Button::new("Ångström gjy", |_| Ok(())).key("action"),
                ]
            };
            let root = ui.mount_tree(
                Column::new([
                    Row::new(pair()).key("row"),
                    Grid::new([Track::fixed(170.into()); 2], pair())?.key("tracks"),
                    Grid::equal(std::num::NonZeroU16::new(2).unwrap(), 170, pair())?.key("equal"),
                ])
                .key("root"),
            )?;
            ui.flush(ui.now())?;
            let mut natural = None;
            for key in ["row", "tracks", "equal"] {
                let label = ui
                    .bounds(&ui.find(&root, &[key, "title"])?.unwrap())?
                    .unwrap();
                let button = ui
                    .bounds(&ui.find(&root, &[key, "action"])?.unwrap())?
                    .unwrap();
                assert_eq!(
                    label.height(),
                    *natural.get_or_insert(label.height()),
                    "{key} {density:?} {scale}"
                );
                assert!((label.center().y() - button.center().y()).abs() < 0.001);
            }
        }
    }
    Ok(())
}

#[test]
fn text_focus_has_room_at_rest_and_does_not_move_ink() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400., 200., 1.)?)?;
    let root = ui.mount_tree(
        Column::new([
            SelectableText::new("Ångström gjy").key("select"),
            Link::new("Ångström gjy", |_| Ok(())).key("link"),
        ])
        .key("root"),
    )?;
    for width in [2., 4., 0., 2.] {
        let theme = ui.theme();
        theme.set_metrics(
            Density::Standard,
            theme
                .metrics(Density::Standard)?
                .with_metric(MetricRole::FocusWidth, Length::new(width)?)?,
        )?;
        ui.flush(ui.now())?;
        let masks = |scene: DisplayList| {
            scene
                .commands()
                .iter()
                .filter_map(|c| match c {
                    DrawCommand::DrawMask { rect, .. } => Some(*rect),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let rest = masks(ui.paint()?);
        assert_eq!(rest.len(), 2);
        for (index, key) in ["select", "link"].into_iter().enumerate() {
            let id = ui.find(&root, &[key])?.unwrap();
            let outer = ui.bounds(&id)?.unwrap();
            let inset = rest[index].x() - outer.x();
            if width == 0. {
                assert_eq!(inset, 0.);
            } else {
                assert!(
                    inset > width + Painter::FOCUS_CONTRAST_WIDTH,
                    "{key} {inset}"
                );
            }
            ui.focus(&id)?;
            ui.flush(ui.now())?;
            assert_eq!(ui.bounds(&id)?, Some(outer));
            assert_eq!(masks(ui.paint()?), rest);
        }
    }
    Ok(())
}

fn page_tree() -> Element {
    Container::page(
        Group::new(
            Column::new([
                Label::new("One").key("first"),
                Label::new("Two").key("second"),
            ])
            .key("column"),
        )
        .key("group"),
    )
    .key("page")
}

fn positions(
    ui: &mut Runtime,
    root: &WidgetId,
) -> std::result::Result<[f32; 3], Box<dyn std::error::Error>> {
    ui.flush(ui.now())?;
    let bounds = |key| -> std::result::Result<Rect, Box<dyn std::error::Error>> {
        Ok(ui
            .bounds(&ui.find_descendant(root, key)?.unwrap())?
            .unwrap())
    };
    let group = bounds("group")?;
    let first = bounds("first")?;
    let second = bounds("second")?;
    Ok([
        group.x(),
        first.x() - group.x(),
        second.y() - first.y() - first.height(),
    ])
}

#[test]
fn page_group_and_sibling_spacing_have_independent_owners() -> Result {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        let mut ui = crate::support::noto_runtime();
        ui.theme().set_density(density)?;
        let base = ui.theme().metrics(density)?;
        let root = ui.mount_tree(page_tree())?;
        let initial = positions(&mut ui, &root)?;
        let mut metrics = base;
        for (role, value) in [
            (MetricRole::ContentMargin, 23),
            (MetricRole::GroupPadding, 17),
            (MetricRole::ItemGap, 11),
            (MetricRole::SectionGap, 19),
        ] {
            metrics = metrics.with_metric(role, Length::from(value))?;
            ui.theme().set_metrics(density, metrics)?;
            let expected = [
                MetricRole::ContentMargin,
                MetricRole::GroupPadding,
                MetricRole::ItemGap,
            ]
            .map(|r| metrics.metric(r));
            assert_eq!(positions(&mut ui, &root)?, expected);
            let mut fresh = crate::support::noto_runtime();
            fresh.theme().set_density(density)?;
            fresh.theme().set_metrics(density, metrics)?;
            let other = fresh.mount_tree(page_tree())?;
            assert_eq!(positions(&mut fresh, &other)?, expected);
        }
        ui.theme().set_metrics(density, base)?;
        assert_eq!(positions(&mut ui, &root)?, initial);
    }
    Ok(())
}

#[test]
fn grid_alignment_changes_preserve_address_and_row_extent() -> Result {
    let mut ui = crate::support::noto_runtime();
    let grid = |align| {
        Grid::new(
            [Track::fixed(120.into()); 2],
            [
                Label::new("One").key("short"),
                Button::new("Two", |_| Ok(())).key("tall"),
            ],
        )
        .map(|g| g.align(align).key("grid"))
    };
    let root = ui.mount_tree(Column::new([grid(Align::Center)?]).key("root"))?;
    ui.flush(ui.now())?;
    let id = ui.find_descendant(&root, "short")?.unwrap();
    let natural = ui.bounds(&id)?.unwrap().height();
    for align in [Align::Start, Align::End, Align::Stretch, Align::Center] {
        ui.reconcile_children(&root, vec![grid(align)?])?;
        ui.flush(ui.now())?;
        assert_eq!(ui.find_descendant(&root, "short")?, Some(id.clone()));
        let short = ui.bounds(&id)?.unwrap();
        let tall = ui
            .bounds(&ui.find_descendant(&root, "tall")?.unwrap())?
            .unwrap();
        let space = tall.height() - natural;
        let y = match align {
            Align::Start | Align::Stretch => 0.,
            Align::End => space,
            Align::Center => space / 2.,
        };
        assert_eq!(short.y(), y);
        assert_eq!(
            short.height(),
            if align == Align::Stretch {
                tall.height()
            } else {
                natural
            }
        );
    }
    Ok(())
}

#[test]
fn narrow_link_clips_long_text_inside_focus_bands() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(46., 28., 1.)?)?;
    let id = ui.mount_tree(
        Link::new("Long link with descenders", |_| Ok(()))
            .underline(LinkUnderline::Always)
            .key("link"),
    )?;
    ui.flush(ui.now())?;
    ui.focus(&id)?;
    ui.flush(ui.now())?;
    let bounds = ui.bounds(&id)?.unwrap();
    assert_eq!(bounds.width(), 46.);
    let scene = ui.paint()?;
    let mut found = false;
    for command in scene.commands() {
        if let DrawCommand::DrawMask { rect, clip, .. } = command {
            let visible = rect.intersection(clip.unwrap());
            assert!(visible.x() >= 4.);
            assert!(visible.x() + visible.width() <= bounds.width() - 4.);
            found |= visible.width() > 0.;
        }
    }
    assert!(found);
    Ok(())
}

#[test]
fn removable_chip_keeps_leading_clearance_with_zero_horizontal_padding() -> Result {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(300., 60., 0.75)?)?;
        let theme = ui.theme();
        theme.set_density(density)?;
        theme.set_metrics(
            density,
            theme
                .metrics(density)?
                .with_metric(MetricRole::ControlPaddingX, Length::new(0.)?)?,
        )?;
        let root = ui.mount_tree(
            Row::new([Chip::removable("Ångström", |_| Ok(())).key("chip")]).key("row"),
        )?;
        ui.flush(ui.now())?;
        let id = ui.find(&root, &["chip"])?.unwrap();
        let bounds = ui.bounds(&id)?.unwrap();
        let scene = ui.paint()?;
        let clips: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::DrawMask {
                    clip: Some(clip), ..
                } if clip.width() < bounds.width() => Some(*clip),
                _ => None,
            })
            .collect();
        assert!(clips.len() >= 2, "{density:?} {clips:?}");
        for clip in clips {
            assert!(clip.x() >= bounds.x() + 4.);
            assert!(clip.x() + clip.width() <= bounds.x() + bounds.width() - 4.);
        }
    }
    Ok(())
}

#[test]
fn breadcrumb_reserves_the_same_focus_area_as_a_link() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(480., 200., 1.)?)?;
    let theme = ui.theme();
    theme.set_density(Density::Compact)?;
    let base = theme.metrics(Density::Compact)?;
    let title = "Ångström gjy";
    let root = ui.mount_tree(
        Column::new([
            Link::new(title, |_| Ok(())).key("link"),
            Breadcrumb::new(
                [
                    BreadcrumbSegment::new("parent", title),
                    BreadcrumbSegment::new("current", "More"),
                ],
                |_, _| Ok(()),
            )?
            .key("path"),
        ])
        .key("root"),
    )?;
    for width in [2., 4., 2.] {
        theme.set_metrics(
            Density::Compact,
            base.with_metric(MetricRole::FocusWidth, Length::new(width)?)?,
        )?;
        ui.flush(ui.now())?;
        let link = ui.bounds(&ui.find(&root, &["link"])?.unwrap())?.unwrap();
        let crumb = ui
            .bounds(&ui.find(&root, &["path", "parent"])?.unwrap())?
            .unwrap();
        assert!(crumb.width() >= link.width(), "{crumb:?} {link:?}");
        assert!(crumb.height() >= link.height());
    }
    Ok(())
}

#[test]
fn toolbar_row_and_tab_boundaries_have_exactly_one_gap() -> Result {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(480., 320., 1.)?)?;
        let theme = ui.theme();
        theme.set_density(density)?;
        let base = theme.metrics(density)?;
        let toolbar = Toolbar::new(
            &ui,
            [ToolGroup::new(
                "tools",
                [Button::new("Save", |_| Ok(())).key("save")],
            )],
        )?;
        let page = Container::page(
            Column::new([
                toolbar.key("toolbar"),
                Row::new([Button::new("Edit", |_| Ok(())).key("edit")]).key("row"),
                Label::new("Notes").key("notes"),
            ])
            .key("content"),
        );
        let root = ui.mount_tree(
            Tabs::new([Tab::new("general", "General", page.key("page"))]).key("tabs"),
        )?;
        for metrics in [
            base,
            base.with_metric(MetricRole::ContentMargin, Length::from(23))?
                .with_metric(MetricRole::ItemGap, Length::from(11))?,
            base,
        ] {
            theme.set_metrics(density, metrics)?;
            ui.flush(ui.now())?;
            let bounds = |key| -> std::result::Result<Rect, Box<dyn std::error::Error>> {
                Ok(ui
                    .bounds(&ui.find_descendant(&root, key)?.unwrap())?
                    .unwrap())
            };
            let bar = bounds("toolbar")?;
            let row = bounds("row")?;
            let notes = bounds("notes")?;
            let margin = metrics.metric(MetricRole::ContentMargin);
            let gap = metrics.metric(MetricRole::ItemGap);
            assert_eq!(bar.x(), margin);
            assert_eq!(bar.y(), metrics.metric(MetricRole::TabHeight) + margin);
            assert_eq!(row.y(), bar.y() + bar.height() + gap);
            assert_eq!(notes.y(), row.y() + row.height() + gap);
        }
    }
    Ok(())
}

#[test]
fn control_padding_tracks_each_theme_axis_and_preserves_a_flush_wrapper() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(480., 320., 1.25)?)?;
    let theme = ui.theme();
    let content = || {
        Container::default()
            .preferred_size(Size::new(60., 20.).unwrap())
            .key("item")
    };
    let root = ui.mount_tree(
        Column::new([
            Container::new(content()).key("flush"),
            Container::control(content()).key("control"),
            Group::new(content())
                .padding_x(MetricRole::ControlPaddingX)
                .padding_y(0)
                .key("group"),
            Container::page(content()).padding_y(0).key("page"),
        ])
        .key("root"),
    )?;
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        theme.set_density(density)?;
        let base = theme.metrics(density)?;
        let wider = base.with_metric(MetricRole::ControlPaddingX, Length::from(21))?;
        for metrics in [
            base,
            wider,
            wider.with_metric(MetricRole::ControlPaddingY, Length::from(3))?,
            base,
        ] {
            theme.set_metrics(density, metrics)?;
            ui.flush(ui.now())?;
            let x = metrics.metric(MetricRole::ControlPaddingX);
            let y = metrics.metric(MetricRole::ControlPaddingY);
            for (key, left, top) in [
                ("flush", 0., 0.),
                ("control", x, y),
                ("group", x, 0.),
                ("page", metrics.metric(MetricRole::ContentMargin), 0.),
            ] {
                let frame = ui.bounds(&ui.find(&root, &[key])?.unwrap())?.unwrap();
                let child = ui
                    .bounds(&ui.find(&root, &[key, "item"])?.unwrap())?
                    .unwrap();
                assert_eq!(frame.width(), 60. + 2. * left);
                assert_eq!(frame.height(), 20. + 2. * top);
                assert_eq!(
                    child.values(),
                    [frame.x() + left, frame.y() + top, 60., 20.]
                );
                let inspected = ui
                    .inspect()
                    .components
                    .into_iter()
                    .find(|c| c.key == key)
                    .unwrap();
                assert_eq!(
                    inspected.details.box_model.padding,
                    Some([top, left, top, left])
                );
            }
        }
    }
    Ok(())
}

#[test]
fn changing_one_axis_updates_hits_without_replacing_the_child() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(240., 96., 1.25)?)?;
    let active = ui.signal(false);
    let frame = |x: u16| {
        Container::new(Checkbox::new(active.clone(), "Active").key("toggle"))
            .padding_y(17)
            .padding(5)
            .padding_x(x)
            .key("frame")
    };
    let root = ui.mount_tree(Column::new([frame(30)]).key("root"))?;
    ui.flush(ui.now())?;
    let toggle = ui.find(&root, &["frame", "toggle"])?.unwrap();
    let initial = ui.bounds(&toggle)?.unwrap();
    assert_eq!((initial.x(), initial.y()), (30., 5.));
    let point = Point::new(14., initial.center().y())?;
    crate::support::click_at(&mut ui, point);
    assert!(!active.get()?);
    ui.reconcile_children(&root, vec![frame(0)])?;
    ui.flush(ui.now())?;
    assert_eq!(ui.find(&root, &["frame", "toggle"])?, Some(toggle.clone()));
    let updated = ui.bounds(&toggle)?.unwrap();
    assert_eq!((updated.x(), updated.y()), (0., 5.));
    crate::support::click_at(&mut ui, point);
    assert!(active.get()?);
    Ok(())
}

#[test]
fn constrained_padding_preserves_child_minimum_and_clips_at_the_outer_box() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(120., 96., 1.)?)?;
    let minimum = Size::new(25., 10.)?;
    let child = || {
        Container::default()
            .size_limits(SizeLimits::at_least(minimum))
            .key("child")
    };
    let root = ui.mount_tree(
        Column::new([
            Container::new(child())
                .padding_x(20)
                .padding_y(3)
                .limits(Size::ZERO, Some(Size::new(18., 40.)?))?
                .key("narrow"),
            Group::new(child()).padding(0).padding_y(4).key("group"),
        ])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let narrow = ui.bounds(&ui.find(&root, &["narrow"])?.unwrap())?.unwrap();
    assert_eq!(narrow.values(), [0., 0., 18., 16.]);
    let child = ui
        .bounds(&ui.find(&root, &["narrow", "child"])?.unwrap())?
        .unwrap();
    // Padding consumes the available width. The child retains its hard
    // minimum, with the overflow clipped at the outer container edge.
    assert_eq!(child.values(), [9., 3., 25., 10.]);
    let id = ui.inspection_id(&ui.find(&root, &["narrow", "child"])?.unwrap())?;
    let clip = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.id == id)
        .unwrap()
        .details
        .validation
        .clip
        .unwrap();
    assert_eq!(clip[0] + clip[2], narrow.width());
    let group = ui.bounds(&ui.find(&root, &["group"])?.unwrap())?.unwrap();
    assert_eq!((group.width(), group.height()), (25., 18.));
    Ok(())
}
