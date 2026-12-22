//! An inventory editor: a table edited in place like a spreadsheet.

mod app;
mod model;
#[cfg(feature = "native")]
mod session;

use pert_ui::{ApplicationError, Runtime, RuntimeError};
use std::rc::Rc;

/// Mounted inventory table state kept alive for the lifetime of a host runtime.
pub struct MountedInventory {
    _inventory: Rc<app::Inventory>,
    _commands: app::Commands,
}

impl std::fmt::Debug for MountedInventory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedInventory").finish_non_exhaustive()
    }
}

/// Mounts the inventory editor with `items` generated rows into `ui`.
///
/// # Errors
/// Returns a [`RuntimeError`] if building the table or mounting the widget tree
/// fails.
pub fn mount(ui: &mut Runtime, items: usize) -> Result<MountedInventory, RuntimeError> {
    let (inventory, commands, _) = app::build(ui, items).map_err(ApplicationError::new)?;
    Ok(MountedInventory {
        _inventory: inventory,
        _commands: commands,
    })
}

#[cfg(feature = "native")]
fn items() -> Result<usize, Box<dyn std::error::Error>> {
    match std::env::args()
        .skip_while(|argument| argument != "--items")
        .nth(1)
    {
        Some(items) => Ok(items.parse()?),
        None => Ok(10_000),
    }
}

#[cfg(feature = "native")]
fn window(items: usize) -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::prelude::*;
    App::new("Inventory", move |ui| {
        let (inventory, commands, _) = app::build(ui, items).map_err(|error| {
            pert_ui::ApplicationError::new(std::io::Error::other(error.to_string()))
        })?;
        // The application state keeps them until the application ends.
        Ok((inventory, commands))
    })
    .size(Size::from([1200, 800]))?
    .run()?;
    Ok(())
}

/// Runs the native CLI entry point (`--headless` or desktop window).
///
/// # Errors
/// Returns an error if CLI parsing or running the application fails.
#[cfg(feature = "native")]
pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    let items = items()?;
    if std::env::args().any(|argument| argument == "--headless") {
        session::run(items)
    } else {
        window(items)
    }
}
