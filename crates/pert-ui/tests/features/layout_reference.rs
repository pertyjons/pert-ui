//! A small fixed-font CPU reference for the Linux workspace gate.
use pert_ui::*;

#[test]
fn focused_text_and_grid_reference() -> Result<(), Box<dyn std::error::Error>> {
    use std::{fs, path::Path};
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(280., 128., 1.)?)?;
    let root = ui.mount_tree(
        Container::page(
            Column::new([
                Grid::new(
                    [Track::fixed(110.into()); 2],
                    [
                        Label::new("Category").key("title"),
                        Button::new("Change", |_| Ok(())).key("button"),
                    ],
                )?
                .key("grid"),
                SelectableText::new("Ångström gjy").key("select"),
                Link::new("View details", |_| Ok(())).key("link"),
            ])
            .key("content"),
        )
        .key("page"),
    )?;
    ui.flush(ui.now())?;
    ui.focus(&ui.find_descendant(&root, "select")?.unwrap())?;
    ui.flush(ui.now())?;
    let actual = cpu::CpuRenderer::new().render(&ui.paint()?)?;
    let expected = images::load(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/default-layout.png"),
    )?;
    if expected.width() == actual.width()
        && expected.height() == actual.height()
        && expected.pixels() == actual.pixels()
    {
        return Ok(());
    }
    let out = std::env::temp_dir().join(format!("pert-ui-layout-{}", std::process::id()));
    fs::create_dir_all(&out)?;
    fs::write(out.join("after.png"), actual.encode_png())?;
    fs::write(
        out.join("geometry.txt"),
        format!("{:#?}", ui.inspect().components),
    )?;
    {
        let old = FrameImage::new(
            expected.width(),
            expected.height(),
            expected.pixels().to_vec(),
        )?;
        fs::write(out.join("before.png"), old.encode_png())?;
        if old.width() == actual.width() && old.height() == actual.height() {
            let diff = old
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(actual.pixels().as_chunks::<4>().0)
                .flat_map(|(a, b)| {
                    if a == b {
                        [0, 0, 0, 255]
                    } else {
                        [255, 50, 80, 255]
                    }
                })
                .collect();
            fs::write(
                out.join("difference.png"),
                FrameImage::new(actual.width(), actual.height(), diff)?.encode_png(),
            )?;
        }
    }
    panic!(
        "Review fixed Noto, Standard dark, scale 1 in {}",
        out.display()
    )
}
