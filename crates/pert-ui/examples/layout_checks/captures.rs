//! Images of one part of the interface that can be compared byte for byte.
use crate::Checked;
use pert_ui::{ColorRole, prelude::*, testing::*};

/// Captures the component at `path` as the CPU renderer draws it.
fn capture(ui: &mut Runtime, path: &[&str]) -> Checked<Capture> {
    let path = path.iter().map(|&key| key.to_owned()).collect();
    ui.set_capture_support(true);
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Path(path)));
    // Flushed at the same time, so nothing animates between two captures.
    ui.flush(ui.now())?;
    CpuRenderer::new().serve_captures(ui);
    Ok(pending.try_reply()?.value?)
}

/// A bordered panel beside a status text, with the same viewport, scale,
/// theme, bundled fonts and clock every time.
fn interface(border: ColorRole, status: &str) -> Checked<Runtime> {
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 120.0, 1.5)?)?;
    let panel = Container::new(Element::new("title", Label::new("Output")))
        .padding(12)
        .border_role(border);
    ui.mount_tree(Element::new(
        "main",
        Row::new([
            Element::new("panel", panel),
            Element::new("status", Label::new(status)),
        ]),
    ))?;
    Driver::new(&mut ui).settle()?;
    Ok(ui)
}

pub fn check() -> Checked {
    let panel = ["main", "panel"];
    let mut ui = interface(ColorRole::Outline, "Ready")?;
    let first = capture(&mut ui, &panel)?;
    assert!(!first.clipped && first.scale == 1.5);
    let mut again = interface(ColorRole::Outline, "Ready")?;
    for repeated in [capture(&mut ui, &panel)?, capture(&mut again, &panel)?] {
        assert_eq!(repeated.image, first.image);
        assert_eq!(repeated.region, first.region);
    }

    // A changed border shows in the panel's image.
    let mut changed = interface(ColorRole::Primary, "Ready")?;
    assert_ne!(capture(&mut changed, &panel)?.image, first.image);

    // A changed status shows in the window's image and not in the panel's.
    let mut elsewhere = interface(ColorRole::Outline, "Armed")?;
    assert_eq!(capture(&mut elsewhere, &panel)?.image, first.image);
    let main = capture(&mut ui, &["main"])?;
    assert_ne!(capture(&mut elsewhere, &["main"])?.image, main.image);
    Ok(())
}
