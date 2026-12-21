//! Alignment and spacing in one coordinate space, at any zoom.
use crate::{Checked, fixture::*, placement::component};
use pert_ui::{ScaleLimits, ViewScale, ViewTransform, ZoomController, ZoomView};
use pert_ui::{prelude::*, testing::*};

/// Why two boxes have no common coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Incomparable {
    /// One of them is not laid out where it is now.
    Unmeasured,
    /// They are in two windows. How those lie relative to each other on the
    /// screen is the window system's, so a caller needs a mapping of its own.
    Windows,
    /// They are shown at two scales.
    Scales,
}

/// The distance from the top left corner of the component at `from` to that of
/// the one at `to`, in the local pixels both are laid out in, so a tolerance
/// means the same at every zoom. Both are read from `ui`: boxes of two
/// runtimes have nothing in common, which their numbers would not show.
pub fn offset(ui: &Runtime, from: &[&str], to: &[&str]) -> Checked<Result<[f32; 2], Incomparable>> {
    let (from, to) = (component(ui, from)?, component(ui, to)?);
    if from.window != to.window {
        return Ok(Err(Incomparable::Windows));
    }
    if from.view_scale != to.view_scale {
        return Ok(Err(Incomparable::Scales));
    }
    let boxes = (
        from.details.box_model.border_box,
        to.details.box_model.border_box,
    );
    let (Some(start), Some(end)) = boxes else {
        return Ok(Err(Incomparable::Unmeasured));
    };
    Ok(Ok(
        [0, 1].map(|axis| (end[axis] - start[axis]) / from.view_scale)
    ))
}

pub fn check() -> Checked {
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    let view = ZoomController::new(&ui);
    let mut fields = Vec::new();
    // The third field is three pixels to the right of the column.
    for (key, x, y) in [
        ("first", 20.0, 20.0),
        ("second", 20.0, 80.0),
        ("third", 23.0, 140.0),
    ] {
        let value = IntegerInput::new(ui.signal(1_i64));
        fields.push((Point::new(x, y)?, Element::new(key, value)));
    }
    let zoom = ZoomView::new(fields)
        .scale_limits(ScaleLimits::new(ViewScale::new(0.5)?, ViewScale::new(4.0)?))
        .controller(&view);
    ui.mount_tree(Element::new("canvas", zoom))?;

    let tolerance = 0.5;
    for scale in [1.0, 2.5] {
        view.set(ViewTransform::new(
            ViewScale::new(scale)?,
            Point::new(7.0, 5.0)?,
        ))?;
        Driver::new(&mut ui).settle()?;
        let [first, second, third] = ["first", "second", "third"].map(|field| ["canvas", field]);
        assert_eq!(component(&ui, &first)?.view_scale, scale);
        let [x, y] = offset(&ui, &first, &second)?.map_err(|e| format!("{e:?}"))?;
        assert!(x.abs() <= tolerance && (y - 60.0).abs() <= tolerance);
        let [x, _] = offset(&ui, &second, &third)?.map_err(|e| format!("{e:?}"))?;
        assert!(
            x.abs() > tolerance,
            "the displaced field is found at {scale}"
        );
        if scale != 1.0 {
            let canvas = offset(&ui, &["canvas"], &first)?;
            assert_eq!(canvas, Err(Incomparable::Scales));
        }
    }

    // Two windows each start at zero, so equal numbers there mean nothing.
    let mut fixture = Fixture::new(Cover::None)?;
    assert!(offset(&fixture.ui, GAIN, MONITOR_GAIN)?.is_ok());
    fixture.detach_monitor()?;
    let detached = component(&fixture.ui, MONITOR_GAIN)?;
    assert!(detached.details.box_model.border_box.is_some());
    let windows = offset(&fixture.ui, GAIN, MONITOR_GAIN)?;
    assert_eq!(windows, Err(Incomparable::Windows));
    let unmeasured = Fixture::mounted(Cover::None)?;
    let before_layout = offset(&unmeasured.ui, GAIN, MONITOR_GAIN)?;
    assert_eq!(before_layout, Err(Incomparable::Unmeasured));
    Ok(())
}
