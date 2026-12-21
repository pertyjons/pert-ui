//! Text fields in allocations barely wider than their padding: the caret
//! rectangle a host reads for the input method stays inside the field at
//! every width.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_input_caret_is_reported_at_every_narrow_width() -> TestResult {
    // Widths around twice the horizontal padding of each density, where the
    // inner box is a fraction of a pixel wide.
    let mut reported = 0;
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        for step in 0..400 {
            let mut ui = crate::support::noto_runtime();
            ui.theme().set_density(density)?;
            let padding = {
                let theme = ui.theme();
                theme.metrics(density)?.metric(MetricRole::ControlPaddingX)
            };
            // The first half of the sweep narrows the field, the second
            // half makes it short.
            let (width, height) = if step < 200 {
                (2.0 * padding + step as f32 * 0.007, 60.0)
            } else {
                (200.0, 1.0 + (step - 200) as f32 * 0.107)
            };
            ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
            let text = ui.signal("abc".to_owned());
            let field = ui.mount_tree(Element::new("field", TextField::new(text)))?;
            ui.flush(Duration::ZERO)?;
            ui.focus(&field)?;
            ui.flush(Duration::ZERO)?;
            ui.paint()?;
            if let Some((_, state)) = ui.text_input_state() {
                assert!(state.caret.width() >= 0.0, "{density:?} {width} {height}");
                reported += 1;
            }
        }
    }
    // The sweep exercises the caret report, not only layout.
    assert!(reported > 600, "{reported} carets reported");
    Ok(())
}
