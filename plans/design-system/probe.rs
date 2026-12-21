//! Headless observations of public defaults. No corrective spacing.
use pert_ui::{cpu::CpuRenderer, *};
use std::io::Write;

mod comparisons;
mod references;

type Error = Box<dyn std::error::Error>;

fn runtime(
    mode: ThemeMode,
    density: Density,
    scale: f64,
    width: f32,
    height: f32,
) -> Result<Runtime, Error> {
    #[cfg(feature = "system")]
    let ui = Runtime::with_fonts(pert_ui::system_fonts());
    #[cfg(not(feature = "system"))]
    let ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    ui.theme().set_mode(mode)?;
    ui.theme().set_density(density)?;
    Ok(ui)
}

fn capture(mode: ThemeMode, density: Density, scale: f64) -> Result<(), Error> {
    let mut ui = runtime(mode, density, scale, 360., 320.)?;
    let action = || Button::new("Save", |_| Ok(())).key("save");
    let title = "Ångström gjy";
    let root = ui.mount_tree(
        Column::new([
            Toolbar::new(&ui, [ToolGroup::new("file", [action()])])?.key("toolbar"),
            Label::new("After toolbar").key("first"),
            Row::new([action(), Label::new("Row label").key("label")]).key("row"),
            Label::new("After row").key("second"),
            SelectableText::new(title).key("text"),
            Link::new(title, |_| Ok(())).key("link"),
            Tabs::new([Tab::new(
                "general",
                "General",
                Label::new("Inside tab").key("inside"),
            )])
            .key("tabs"),
        ])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let id =
        |key| -> Result<WidgetId, Error> { Ok(ui.find(&root, &[key])?.ok_or("missing child")?) };
    let text = id("text")?;
    let link = id("link")?;
    let bounds =
        |key| -> Result<Rect, Error> { Ok(ui.bounds(&id(key)?)?.ok_or("missing bounds")?) };
    let gap = |a, b| -> Result<f32, Error> {
        let r = bounds(a)?;
        Ok(bounds(b)?.y() - r.y() - r.height())
    };
    let name = format!("{mode:?}-{density:?}-{scale}");
    println!(
        "{name} toolbar={} row={} text={:?} link={:?} tabs={:?}",
        gap("toolbar", "first")?,
        gap("row", "second")?,
        bounds("text")?.values(),
        bounds("link")?.values(),
        bounds("tabs")?.values()
    );
    let mut rest = Vec::new();
    for (state, target) in [("rest", None), ("text", Some(text)), ("link", Some(link))] {
        let area = target.as_ref().map(|t| ui.bounds(t)).transpose()?.flatten();
        if let Some(target) = target {
            ui.focus(&target)?;
            ui.flush(ui.now())?;
        }
        let image = CpuRenderer::new().render(&ui.paint()?)?;
        if let Some(area) = area {
            // Each text sample is alone on a uniform row. Compare previously
            // painted ink with that same row after programmatic focus.
            let px = |v: f32| (f64::from(v) * scale).round() as usize;
            let stride = image.width() as usize * 4;
            let mut changed = 0;
            for y in px(area.y())..px(area.y() + area.height()) {
                let row = y * stride;
                let bg = &rest[row + stride - 4..row + stride];
                for x in px(area.x())..px(area.x() + area.width()) {
                    let i = row + x * 4;
                    if &rest[i..i + 4] != bg && rest[i..i + 4] != image.pixels()[i..i + 4] {
                        changed += 1;
                    }
                }
            }
            println!("{name} {state} changed ink pixels={changed}");
        } else {
            rest.extend_from_slice(image.pixels());
        }
        save(
            &format!("{name}-{state}"),
            image.width(),
            image.height(),
            image.pixels(),
        )?;
    }
    Ok(())
}

fn save(name: &str, width: u32, height: u32, pixels: &[u8]) -> Result<(), Error> {
    let mut file = std::fs::File::create(format!("{name}.pam"))?;
    write!(
        file,
        "P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n"
    )?;
    file.write_all(pixels)?;
    Ok(())
}

fn main() -> Result<(), Error> {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        references::capture(mode)?;
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            comparisons::spacing(mode, density)?;
            comparisons::font_flow(mode, density)?;
            for scale in [0.75, 1., 1.25, 1.5, 2.] {
                capture(mode, density, scale)?;
                comparisons::focus(mode, density, scale)?;
                comparisons::alignment(mode, density, scale)?;
            }
        }
    }
    Ok(())
}
