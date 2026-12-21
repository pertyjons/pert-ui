//! Shared x state, independent of any panel's size or vertical scale.
use super::{PlotAxis, PlotError};
use pert_ui::{ApplicationError, ReadSignal, RuntimeError, Signal, StateOwner};

/// UI-local x limits, visible interval and optional cursor for one or more
/// plots in the same runtime. Clones share both signals. Zoom and pan keep
/// the cursor in domain units, even when it leaves the visible interval.
///
/// ```
/// use pert_ui::Runtime;
/// use pert_ui_extras::plot::{PlotAxis, PlotLink};
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let link = PlotLink::new(&ui, PlotAxis::log(1., 1000.)?);
/// let other = link.clone();
/// link.set_window(PlotAxis::log(10., 100.)?)?;
/// link.set_cursor(Some(20.))?;
/// assert_eq!(other.window().get()?.bounds(), (10., 100.));
/// assert_eq!(other.cursor().get()?, Some(20.));
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct PlotLink {
    limits: PlotAxis,
    window: Signal<PlotAxis>,
    cursor: Signal<Option<f64>>,
}

impl PlotLink {
    /// Starts at the full limits with no cursor. All linked panels must
    /// use the same domain units and belong to this state owner’s runtime.
    pub fn new(ui: &impl StateOwner, limits: PlotAxis) -> Self {
        Self {
            limits,
            window: ui.signal(limits),
            cursor: ui.signal(None),
        }
    }
    /// Immutable full x range.
    pub fn limits(&self) -> PlotAxis {
        self.limits
    }
    /// Observe the visible x range independently of cursor changes.
    #[must_use]
    pub fn window(&self) -> ReadSignal<PlotAxis> {
        self.window.read_only()
    }
    /// Observe the optional x value independently of window changes.
    #[must_use]
    pub fn cursor(&self) -> ReadSignal<Option<f64>> {
        self.cursor.read_only()
    }
    /// Sets the shared x range. Returns whether the value changed.
    ///
    /// # Errors
    /// Returns [PlotError::InvalidWindow] through [ApplicationError] for
    /// mismatched scales or endpoints outside the limits. Propagates
    /// [Signal::set_changed] failures without modifying the window.
    pub fn set_window(&self, window: PlotAxis) -> Result<bool, RuntimeError> {
        let (a, b) = window.bounds();
        if self.limits.scale() != window.scale()
            || !self.limits.contains(a)
            || !self.limits.contains(b)
        {
            return Err(ApplicationError::new(PlotError::InvalidWindow).into());
        }
        self.window.set_changed(window)
    }
    /// Sets or clears the cursor. Returns whether the value changed.
    ///
    /// # Errors
    /// Returns [PlotError::InvalidCursor] through [ApplicationError] for
    /// nonfinite values or values outside the full limits. Propagates
    /// [Signal::set_changed] failures without modifying the cursor.
    pub fn set_cursor(&self, value: Option<f64>) -> Result<bool, RuntimeError> {
        if value.is_some_and(|x| !self.limits.contains(x)) {
            return Err(ApplicationError::new(PlotError::InvalidCursor).into());
        }
        self.cursor.set_changed(value)
    }
}
