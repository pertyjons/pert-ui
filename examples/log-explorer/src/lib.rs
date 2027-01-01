//! A log explorer over large generated logs with live tailing, filters and
//! grouped source views.

mod app;
mod model;
#[cfg(feature = "native")]
mod session;

use pert_ui::{ApplicationError, Runtime, RuntimeError};
use std::{io, path::PathBuf, rc::Rc, time::Duration};

/// Mounted log explorer state kept alive for the lifetime of a host runtime.
pub struct MountedLogExplorer {
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(dead_code, reason = "keeps mounted explorer alive; polled on wasm32")
    )]
    explorer: Rc<app::Explorer>,
}

impl std::fmt::Debug for MountedLogExplorer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedLogExplorer").finish_non_exhaustive()
    }
}

impl MountedLogExplorer {
    /// Advances the simulated live tail on single-threaded hosts (such as
    /// WebAssembly). On native hosts the tail worker runs on its own thread.
    pub fn tick(&self, delta: Duration) {
        #[cfg(target_arch = "wasm32")]
        self.explorer.tick_tail(delta);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = delta;
    }

    /// Returns whether the simulated live tail is actively running.
    #[must_use]
    pub fn is_tailing(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            self.explorer.is_tailing()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    }
}

/// Mounts the log explorer into `ui`.
///
/// On WebAssembly targets the explorer populates 10,000 synthetic log lines in
/// memory without touching the filesystem.
///
/// # Errors
/// Returns a [`RuntimeError`] if building the tables or mounting the widget
/// tree fails.
pub fn mount(ui: &mut Runtime) -> Result<MountedLogExplorer, RuntimeError> {
    let path = PathBuf::from("sample.log");
    let (explorer, _) = app::build(ui, path).map_err(build_failed)?;
    Ok(MountedLogExplorer { explorer })
}

/// A build failure as the runtime reports it: its message.
fn build_failed(error: app::Error) -> ApplicationError {
    ApplicationError::new(io::Error::other(error.to_string()))
}

#[cfg(feature = "native")]
fn lines() -> Result<u64, Box<dyn std::error::Error>> {
    match std::env::args()
        .skip_while(|argument| argument != "--lines")
        .nth(1)
    {
        Some(lines) => Ok(lines.parse()?),
        None => Ok(50_000),
    }
}

#[cfg(feature = "native")]
fn window(path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::prelude::*;
    App::new("Log explorer", move |ui| {
        let (explorer, _) = app::build(ui, path.clone()).map_err(build_failed)?;
        // The application state keeps it until the application ends.
        Ok(explorer)
    })
    .size(Size::from([1400, 900]))?
    .run()?;
    Ok(())
}

/// Runs the native CLI entry point (`--lines N`, `--headless` or desktop
/// window).
///
/// # Errors
/// Returns an error if generating the temporary log or running the explorer
/// fails.
#[cfg(feature = "native")]
pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    let path =
        std::env::temp_dir().join(format!("pert-ui-log-explorer-{}.log", std::process::id()));
    model::generate(&path, lines()?)?;
    let result = if std::env::args().any(|argument| argument == "--headless") {
        session::run(path.clone(), lines()?)
    } else {
        window(path.clone())
    };
    std::fs::remove_file(&path)?;
    result
}
