use super::*;

/// A user gesture accepted by a [Plot]. All values are domain values.
/// Point clicks carry their original snapshot even when another sample
/// has the same x. Programmatic and sibling writes emit no event.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PlotEvent {
    /// New visible x and y windows after a navigation gesture.
    View(PlotAxis, PlotAxis),
    /// Cursor moved or cleared without an exact point click.
    Cursor(Option<f64>),
    /// Exact point click after snapping the cursor. Includes the source
    /// snapshot, series ID, original x and original y, in that order.
    /// Use the snapshot and ID before resolving the x to a record.
    Point(PlotData, PlotSeriesId, f64, f64),
    /// Layer identity and new visibility after a legend toggle.
    Visibility(PlotSeriesId, bool),
}
pub(super) type Listener = Box<dyn FnMut(&mut EventContext, PlotEvent) -> Result<(), RuntimeError>>;

impl Plot {
    /// Replaces the user gesture listener. Runs synchronously on the UI
    /// thread in input after successful writes. A point click emits one
    /// [PlotEvent::Point] even if the cursor is already there. Drag moves
    /// are immediate. Failures propagate without rollback or replay.
    ///
    /// ```
    /// use pert_ui::{Runtime,prelude::*};
    /// use pert_ui_extras::plot::{Plot, PlotAxis, PlotEvent, PlotSeries, PlotSeriesId};
    /// let mut ui=Runtime::with_fonts(pert_ui::FontSource::none());
    /// let axis=PlotAxis::linear(0.,10.)?;
    /// let line=PlotSeries::line(PlotSeriesId::new(),[(2.,7.)])?;
    /// let selected=ui.signal(None::<f64>);
    /// let chart=Plot::new(axis,axis,[line])?.on_event(move |_,event|{
    ///     if let PlotEvent::Point(_,_,x,_)=event {selected.set(Some(x))?;}
    ///     Ok(())
    /// });
    /// let _root=ui.mount_tree(chart.key("samples"))?;
    /// # Ok::<(),Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_event(
        mut self,
        listener: impl FnMut(&mut EventContext, PlotEvent) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.listener = Some(Box::new(listener));
        self
    }
    /// Overrides legend visibility. Defaults to visible for multiple series.
    /// Tab moves through entries, Space toggles and Tab leaves after the last.
    pub fn legend(mut self, visible: bool) -> Self {
        self.show_legend = Some(visible);
        self
    }
    pub(super) fn emit(
        &mut self,
        cx: &mut EventContext,
        event: PlotEvent,
    ) -> Result<(), RuntimeError> {
        if let Some(listener) = &mut self.listener {
            listener(cx, event)?;
        }
        Ok(())
    }
    pub(super) fn toggle(
        &mut self,
        cx: &mut EventContext,
        id: PlotSeriesId,
    ) -> Result<(), RuntimeError> {
        let visible = self.hidden.remove(&id);
        if !visible {
            self.hidden.insert(id.clone());
        }
        cx.invalidate(Invalidation::Paint);
        self.emit(cx, PlotEvent::Visibility(id, visible))
    }
    pub(super) fn has_legend(&self) -> bool {
        self.show_legend.unwrap_or(self.data.series().len() > 1)
    }
    pub(super) fn entry(&self, area: Rect, i: usize) -> Result<Option<Rect>, GeometryError> {
        if !self.has_legend() {
            return Ok(None);
        }
        let count = ((area.width() / 76.).floor() as usize)
            .min(self.data.series().len())
            .max(1);
        let pitch = (area.width() / count as f32).min(132.);
        let selected = self
            .legend_focus
            .as_ref()
            .and_then(|id| self.data.series().iter().position(|s| s.id() == id))
            .unwrap_or_default();
        let start = (selected + 1).saturating_sub(count);
        if i < start || i >= start + count {
            return Ok(None);
        }
        Ok(Some(Rect::new(
            area.x() + (i - start) as f32 * pitch,
            area.y() - 36.,
            pitch.min(area.width()).max(4.) - 4.,
            28.,
        )?))
    }
}
