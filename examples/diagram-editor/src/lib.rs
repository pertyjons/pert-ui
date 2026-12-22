//! A diagram editor built around a custom canvas widget.

mod app;
mod canvas;
mod editor;
mod model;
#[cfg(feature = "native")]
mod properties;
#[cfg(feature = "native")]
mod session;

use pert_ui::{ApplicationError, FontSource, Runtime, RuntimeError};
use std::{path::PathBuf, rc::Rc};

/// Mounted diagram editor state kept alive for the lifetime of a host runtime.
pub struct MountedDiagramEditor {
    _app: Rc<app::DiagramApp>,
}

impl std::fmt::Debug for MountedDiagramEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedDiagramEditor")
            .finish_non_exhaustive()
    }
}

/// Mounts the diagram editor into `ui`.
///
/// Pass `export_fonts` so the `Export PNG` command can render the diagram onto
/// a headless CPU runtime without requiring the bundled native font crate. On
/// WebAssembly targets files live in an in-memory `/workspace` directory.
///
/// # Errors
/// Returns a [`RuntimeError`] if constructing the editor or mounting the
/// widget tree fails.
pub fn mount(
    ui: &mut Runtime,
    export_fonts: Option<FontSource>,
) -> Result<MountedDiagramEditor, RuntimeError> {
    let dir = if cfg!(target_arch = "wasm32") {
        PathBuf::from("/workspace")
    } else {
        std::env::temp_dir().join("pert-ui-diagram-editor")
    };
    let mounted = app::build_with_fonts(ui, dir, export_fonts)
        .map_err(|error| ApplicationError::new(std::io::Error::other(error.to_string())))?;
    Ok(MountedDiagramEditor { _app: mounted })
}

#[cfg(feature = "native")]
fn folder() -> PathBuf {
    std::env::args()
        .skip_while(|argument| argument != "--dir")
        .nth(1)
        .map_or_else(
            || std::env::temp_dir().join("pert-ui-diagram-editor"),
            PathBuf::from,
        )
}

#[cfg(feature = "native")]
fn application(
    dir: PathBuf,
) -> Result<pert_ui::App<Rc<app::DiagramApp>>, Box<dyn std::error::Error>> {
    use pert_ui::prelude::*;
    std::fs::create_dir_all(&dir)?;
    Ok(App::new("Diagram editor", move |ui| {
        Ok(app::build(ui, dir.clone()).map_err(|error| {
            pert_ui::ApplicationError::new(std::io::Error::other(error.to_string()))
        })?)
    })
    .size(Size::from([1200, 800]))?
    .on_error(|_, diagram, error| {
        match diagram
            .editor
            .status
            .set(format!("Something went wrong: {error}"))
        {
            Ok(()) => ErrorAction::Retry,
            Err(_) => ErrorAction::Exit,
        }
    })
    .on_close(|ui, diagram, _| {
        Ok(match app::close_requested(diagram, ui)? {
            None => NativeCloseAction::Close,
            Some(decision) => NativeCloseAction::Defer(decision),
        })
    }))
}

#[cfg(feature = "native")]
fn window() -> Result<(), Box<dyn std::error::Error>> {
    application(folder())?.run()?;
    Ok(())
}

#[cfg(feature = "native")]
pub(crate) fn noto_fonts() -> FontSource {
    FontSource::fixed(
        pert_ui::FontData::from_static(pert_ui_noto::SANS),
        pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

/// Runs the native CLI entry point (`--properties`, `--headless` or desktop
/// window).
///
/// # Errors
/// Returns an error if creating the workspace folder or running the editor
/// fails.
#[cfg(feature = "native")]
pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--properties") {
        return properties::run();
    }
    if !std::env::args().any(|argument| argument == "--headless") {
        return window();
    }
    session::run(
        std::env::temp_dir().join(format!("pert-ui-diagram-session-{}", std::process::id())),
    )
}

#[cfg(test)]
mod tests {
    /// The canvas module shows that a widget needs only the `component` glob.
    #[test]
    fn the_canvas_imports_only_component_from_pert_ui() {
        let uses: Vec<&str> = include_str!("canvas.rs")
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//") && line.contains("pert_ui"))
            .collect();
        assert_eq!(uses, ["use pert_ui::component::*;"]);
    }
}
