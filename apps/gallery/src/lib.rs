//! The `pert-ui` component gallery, reusable from both the native CLI binary
//! and custom hosts such as `pert-ui-web`.

mod brand;
mod card;
mod catalogue;
#[cfg(feature = "native")]
mod checks;
#[cfg(feature = "native")]
mod cli;
mod code;
mod gallery;
mod history;
mod language;
mod live;
#[cfg(feature = "mcp")]
mod mcp;
#[cfg(feature = "native")]
mod multi_window;
mod pages;
mod samples;
mod search;
mod shell;
#[cfg(all(test, feature = "native"))]
mod tests;
mod workspace;

use pert_ui::{Runtime, WidgetId};
use std::{fmt, time::Duration};

/// Shared error type for gallery page constructors: [`pert_ui::AppError`] on
/// native builds and a boxed error when built without the `native` feature.
#[cfg(feature = "native")]
pub(crate) type GalleryError = pert_ui::AppError;
#[cfg(not(feature = "native"))]
pub(crate) type GalleryError = Box<dyn std::error::Error>;

/// Failure while mounting or navigating the component gallery inside a host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GalleryMountError(String);

impl fmt::Display for GalleryMountError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for GalleryMountError {}

/// Explicit bundled Noto Sans / Noto Sans Mono source for deterministic
/// gallery sessions, screenshots, checks and tests.
///
/// # Panics
/// Panics only if the bundled `pert-ui-noto` font bytes fail validation.
#[cfg(feature = "noto")]
pub fn noto_fonts() -> pert_ui::FontSource {
    pert_ui::FontSource::fixed(
        pert_ui::FontData::from_static(pert_ui_noto::SANS),
        pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

/// Builds a deterministic fixed [`pert_ui::FontSource`] from caller-supplied
/// proportional and monospace font bytes (for example fetched separately over
/// HTTP in a WebAssembly host).
///
/// # Errors
/// Returns [`GalleryMountError`] if either font buffer is rejected by the
/// runtime.
pub fn fonts_from_bytes(
    sans: Vec<u8>,
    mono: Vec<u8>,
) -> Result<pert_ui::FontSource, GalleryMountError> {
    pert_ui::FontSource::fixed(
        pert_ui::FontData::from_owned(sans),
        pert_ui::FontData::from_owned(mono),
    )
    .map_err(|error| GalleryMountError(error.to_string()))
}

/// A fresh runtime explicitly pinned to [`pert_ui_noto`] fonts for tests and
/// native gallery modes.
#[cfg(any(test, feature = "native"))]
pub(crate) fn noto_runtime() -> pert_ui::Runtime {
    pert_ui::Runtime::with_fonts(
        pert_ui::FontSource::fixed(
            pert_ui::FontData::from_static(pert_ui_noto::SANS),
            pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

/// A mounted component gallery inside a caller-owned [`Runtime`].
///
/// Custom hosts (such as `pert-ui-web`) mount the gallery through
/// [`Self::mount`], optionally open a specific page with [`Self::open_page`],
/// and drive synthetic live data on single-threaded targets with
/// [`Self::tick_live`].
pub struct MountedGallery {
    root: WidgetId,
    producer: live::ProducerHandle,
}

impl fmt::Debug for MountedGallery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MountedGallery")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl MountedGallery {
    /// Mounts the complete component gallery tree into `ui`.
    ///
    /// Native hosts are expected to handle requests for separate windows.
    /// On `wasm32`, detaching views into separate OS windows is disabled,
    /// and synthetic live data is driven on the UI thread through
    /// [`Self::tick_live`].
    ///
    /// # Errors
    /// Returns [`GalleryMountError`] when constructing or mounting any gallery
    /// page fails.
    pub fn mount(ui: &mut Runtime) -> Result<Self, GalleryMountError> {
        Self::mount_with_alternate_font(ui, None)
    }

    /// Mounts the complete component gallery tree into `ui`, optionally
    /// supplying an explicit [`pert_ui::FontData`] for the Fonts & icons page's
    /// custom-font demonstration (useful when `noto` is disabled and fonts were
    /// fetched externally). As with [`Self::mount`], native hosts are expected
    /// to handle requests for separate windows.
    ///
    /// # Errors
    /// Returns [`GalleryMountError`] when constructing or mounting any gallery
    /// page fails.
    pub fn mount_with_alternate_font(
        ui: &mut Runtime,
        alternate_font: Option<pert_ui::FontData>,
    ) -> Result<Self, GalleryMountError> {
        Self::mount_for_host(ui, alternate_font, !cfg!(target_arch = "wasm32"))
    }

    fn mount_for_host(
        ui: &mut Runtime,
        alternate_font: Option<pert_ui::FontData>,
        can_detach: bool,
    ) -> Result<Self, GalleryMountError> {
        let mut gallery =
            gallery::Gallery::new().map_err(|error| GalleryMountError(error.to_string()))?;
        if let Some(font) = alternate_font {
            gallery = gallery.with_alternate_font(font);
        }
        let producer = gallery.producer();
        let root = gallery
            .mount_for_host(ui, can_detach)
            .map_err(|error| GalleryMountError(error.to_string()))?;
        Ok(Self { root, producer })
    }

    /// Root widget identity of the mounted gallery.
    #[must_use]
    pub fn root(&self) -> &WidgetId {
        &self.root
    }

    /// Reveals the gallery page matching `key` (for example `"gradients"` or
    /// `"windows"`), returning `Ok(true)` if a page with that key was found and
    /// revealed.
    ///
    /// # Errors
    /// Returns [`GalleryMountError`] if the runtime rejects flushing or
    /// revealing the target widget.
    pub fn open_page(&self, ui: &mut Runtime, key: &str) -> Result<bool, GalleryMountError> {
        let Some((category, page)) = catalogue::by_key(key) else {
            return Ok(false);
        };
        reveal_page(ui, &self.root, category, page)
    }

    /// Whether a live-data page currently has its `Run` toggle enabled.
    #[must_use]
    pub fn has_live_producer_running(&self) -> bool {
        self.producer.is_running()
    }

    /// Advances the synthetic live-data producer by `delta` on single-threaded
    /// targets (`wasm32`) while a live page is running; does nothing on native
    /// targets where the producer thread runs independently.
    pub fn tick_live(&self, delta: Duration) {
        self.producer.tick(delta);
    }
}

/// Reveals a catalogue page without adding a visit to Back and Forward.
/// Returns `false` if the page is absent or blocked, for example by a dialog.
fn reveal_page(
    ui: &mut Runtime,
    root: &WidgetId,
    category: &catalogue::Category,
    page: &catalogue::Entry,
) -> Result<bool, GalleryMountError> {
    let failed = |error: &dyn fmt::Display| GalleryMountError(error.to_string());
    ui.flush(ui.now()).map_err(|error| failed(&error))?;
    let tabs = gallery::gallery_tabs(ui, root).map_err(|error| failed(&error))?;
    let address = [category.key, "category-pages", page.key];
    let found = ui.find(&tabs, &address).map_err(|error| failed(&error))?;
    let Some(target) = found else {
        return Ok(false);
    };
    let outcome = ui.reveal(&target).map_err(|error| failed(&error))?;
    Ok(outcome.is_revealed())
}

/// Runs the gallery without a window for the MCP client that started this
/// process (`pert-ui-gallery-mcp`).
#[cfg(feature = "mcp")]
pub fn run_mcp() -> std::process::ExitCode {
    mcp::run_cli()
}

/// Runs the native gallery CLI (`pert-ui-gallery`).
#[cfg(feature = "native")]
pub fn run_cli() -> std::process::ExitCode {
    cli::run_cli()
}
