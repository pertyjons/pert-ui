//! Reusable WebAssembly browser host for `pert-ui`.
//!
//! `pert-ui-web` drives a [`pert_ui::Runtime`] through
//! [`pert_ui::host::HostIntegration`], presenting frames with hardware WebGPU
//! ([`pert_ui_wgpu`]) when available and falling back to CPU rendering
//! ([`pert_ui::cpu::CpuRenderer`] + Canvas 2D) otherwise.
//!
//! Applications supply their UI tree, fonts and optional per-frame hooks via
//! [`WebApp`], mirroring the desktop `pert_ui::App` builder pattern.

#![forbid(unsafe_code)]
#![deny(missing_docs, missing_debug_implementations)]

mod app;
mod clipboard;
mod dom;
mod error;
mod events;
mod frame;
mod ime;
mod keyboard;
mod renderer;
mod session;
mod wake;

pub use app::{ActiveRenderer, FrameStats, RendererPreference, WebApp};
pub use error::WebAppError;
pub use session::WebSession;
