use crate::{
    Color, PaintRole,
    runtime::RuntimeError,
    theme::{
        metrics::ThemeMode,
        palette::{COLOR_ROLES, ColorRole},
    },
};
use std::rc::Rc;

/// A failed paint leaves what the component reads as the last successful
/// one recorded it, for both kinds of role and both paint callbacks.
#[test]
fn a_failed_paint_keeps_the_recorded_subscription() {
    struct Reader(Rc<std::cell::Cell<bool>>);
    impl crate::Component for Reader {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut crate::Painter) -> Result<(), crate::DrawError> {
            let (color, paint) = if self.0.get() {
                (ColorRole::Error, PaintRole::ButtonFrame)
            } else {
                (ColorRole::Surface, PaintRole::FloatingTitle)
            };
            let _ = p.color(color);
            let _ = p.resolve_paint(paint, crate::Rect::from_size(p.size()));
            Ok(())
        }
        fn paint_foreground(&self, _: &mut crate::Painter) -> Result<(), crate::DrawError> {
            if self.0.get() {
                return Err(crate::DrawError::Scene(crate::SceneError::InvalidColor));
            }
            Ok(())
        }
    }
    let fail = Rc::new(std::cell::Cell::new(false));
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(crate::Viewport::new(80., 40., 1.).unwrap())
        .unwrap();
    ui.mount_tree(crate::Element::new("reader", Reader(fail.clone())))
        .unwrap();
    ui.flush(std::time::Duration::ZERO).unwrap();
    ui.paint().unwrap();
    let read = |ui: &crate::Runtime| -> Vec<(u64, u64)> {
        let nodes = ui.shared.nodes.borrow();
        let reads = |node: &std::rc::Weak<super::super::Node>| {
            let node = node.upgrade().unwrap();
            let reads = node.reads.paint.borrow();
            (reads.colors.mask(), reads.paints.mask())
        };
        nodes.values().map(reads).collect()
    };
    let masks = |color: ColorRole, paint: PaintRole| vec![(color.mask(), paint.mask())];
    let painted = masks(ColorRole::Surface, PaintRole::FloatingTitle);
    assert_eq!(read(&ui), painted);
    fail.set(true);
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Surface, Color::ACCENT)
        .unwrap();
    ui.flush(std::time::Duration::ZERO).unwrap();
    assert_eq!(
        ui.paint(),
        Err(crate::DrawError::Scene(crate::SceneError::InvalidColor))
    );
    assert_eq!(read(&ui), painted, "the failed paint read other roles");
}

/// Every role's default source, so an unintended follower fails as well as
/// a missing one. The facade's theme tests cover resolution and overrides.
#[test]
fn exactly_the_documented_roles_follow_their_sources() {
    use ColorRole::*;
    let followers = [
        (OnButton, OnSurface),
        (OnTab, OnSurface),
        (OnSelection, OnSurface),
        (OnTextSelection, OnSurface),
        (OnSurfaceContainer, OnSurface),
        (OnPrimaryContainer, OnSurface),
        (OnSecondaryContainer, OnSurface),
        (OnErrorContainer, OnSurface),
        (OnWarningContainer, OnSurface),
        (OnInfoContainer, OnSurface),
        (OnSuccessContainer, OnSurface),
        (PanelBorder, Divider),
        (Tooltip, Surface),
        (OnTooltip, OnSurface),
        (TooltipBorder, Divider),
        (ButtonPressed, Primary),
        (OnButtonPressed, OnPrimary),
    ];
    for role in COLOR_ROLES {
        let expected = followers
            .iter()
            .find(|(follower, _)| *follower == role)
            .map(|(_, source)| *source);
        assert_eq!(role.follows(), expected, "{role:?}");
    }
}
