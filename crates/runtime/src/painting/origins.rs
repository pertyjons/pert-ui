//! Which component, and which part of it, a composed scene's drawing comes
//! from.

use super::painter::Painter;
use crate::{Rect, SemanticRole, SurfaceKind};

/// What a part of a control is, which a component may say with
/// [`Painter::with_part`] while it draws.
///
/// It names the part and not how it should look: whether a track is sunk or a
/// handle raised belongs to the host that presents the scene. The built-in
/// controls mark their parts through the same public method. Drawing without a
/// part is content or decoration, such as text, icons, carets, selections and
/// separate focus rings.
///
/// Kinds can be added in a minor version, so match with a fallback.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum PaintPart {
    /// The body of a button, a field, a checkbox or radio box, a tab, a bar, a
    /// panel, a container or an annotation box: its fill, its outline and its
    /// shadow. A control that shows focus or an error by the color and width of
    /// its outline draws that as part of its frame.
    Frame,
    /// The rail or scale that a value moves along, as in a slider, a fader, a
    /// switch, a progress bar, a level meter, a knob, a gauge or a color strip.
    Track,
    /// The part of a track or scale that shows the value.
    Fill,
    /// What a person drags or a switch moves along its track: a slider or
    /// scrollbar thumb, a fader handle, a knob dial, a color-picker thumb, a
    /// resize grip or a switch thumb.
    Handle,
}

/// Successive drawing commands of a scene with the same origin; see
/// [`PaintOrigins::runs`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct OriginRun {
    /// The component that drew them, as
    /// [`ComponentInspection::id`](crate::ComponentInspection::id) numbers it.
    /// A number belongs to one runtime, which never uses it again for another
    /// component.
    pub component_id: u64,
    /// The part the component marked them as, or `None` for content and
    /// decoration.
    pub part: Option<PaintPart>,
    /// Whether [`Component::paint_foreground`](crate::Component::paint_foreground)
    /// drew them, above the component's children, rather than
    /// [`Component::paint`](crate::Component::paint), below them.
    pub foreground: bool,
    /// How many commands the run covers, at least one.
    pub count: u32,
}

/// A component as it was when a scene was painted; see
/// [`PaintOrigins::components`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PresentedComponent {
    /// The component, as [`OriginRun::component_id`] numbers it.
    pub id: u64,
    /// The component it is presented in, or `None` for a root. It is in the
    /// same snapshot.
    pub presentation_parent: Option<u64>,
    /// Its box in window-logical pixels, before any clip. It can be empty, and
    /// it can lie outside what its ancestors show.
    pub bounds: Rect,
    /// What it is to a person, or `None` for a component that reports no
    /// [`Semantics`](crate::Semantics), such as a layout container. It is what
    /// [`Component::inspect`](crate::Component::inspect) reported after the
    /// component's latest update or layout.
    pub role: Option<SemanticRole>,
    /// How it is lifted above the ordinary content, for the root of a popup, a
    /// menu, a dialog, tooltip help or notifications. `None` for everything
    /// else, also for what lies inside such a root.
    pub surface: Option<SurfaceKind>,
}

/// Where the drawing of one [`DisplayList`](crate::DisplayList) comes from,
/// returned beside it by
/// [`Runtime::paint_attributed`](crate::Runtime::paint_attributed).
///
/// It is an owned snapshot of that frame. It keeps no reference to the runtime
/// and can be sent to another thread. Two are equal when they say the same,
/// which two runtimes seldom do, since each numbers its own components.
///
/// # Counting commands
///
/// [`runs`](Self::runs) and [`unclipped_rects`](Self::unclipped_rects) count
/// the commands that draw, in the scene's order, and skip
/// [`DrawCommand::PushLayer`](crate::DrawCommand::PushLayer) and
/// [`DrawCommand::PopLayer`](crate::DrawCommand::PopLayer). The runs cover all
/// of them, so their counts add up to the number of such commands. A run can
/// begin in one layer and end in another: it is not a unit to draw at once.
///
/// ```
/// use pert_ui_runtime::{
///     Color, Component, DrawCommand, DrawError, Element, FontSource, PaintPart, Painter, Rect,
///     Runtime, RuntimeError, UpdateContext, Viewport,
/// };
///
/// struct Gauge;
/// impl Component for Gauge {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
///         Ok(())
///     }
///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
///         let size = p.size();
///         let half = Rect::new(0.0, 0.0, size.width() / 2.0, size.height())?;
///         p.with_part(PaintPart::Track, |p| {
///             p.fill_rect(Rect::from_size(size), Color::SURFACE);
///         });
///         p.with_part(PaintPart::Fill, |p| p.fill_rect(half, Color::ACCENT));
///         Ok(())
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(FontSource::none());
/// ui.set_viewport(Viewport::new(80.0, 20.0, 1.0)?)?;
/// ui.mount_tree(Element::new("gauge", Gauge))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// let (scene, origins) = ui.paint_attributed()?;
///
/// let draws = scene.commands().iter().filter(|command| {
///     !matches!(command, DrawCommand::PushLayer { .. } | DrawCommand::PopLayer)
/// });
/// let runs = origins.runs().iter();
/// let of_each = runs.flat_map(|run| std::iter::repeat_n(run, run.count as usize));
/// let parts: Vec<_> = draws.zip(of_each).map(|(_, run)| run.part).collect();
/// assert_eq!(parts, [Some(PaintPart::Track), Some(PaintPart::Fill)]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintOrigins {
    runs: Vec<OriginRun>,
    unclipped_rects: Vec<(usize, Rect)>,
    components: Vec<PresentedComponent>,
}

impl PaintOrigins {
    /// The origins of the drawing commands in the scene's order. Neighboring
    /// runs differ, unless one would count beyond `u32`.
    #[must_use]
    pub fn runs(&self) -> &[OriginRun] {
        &self.runs
    }

    /// The whole rectangles of the
    /// [`DrawCommand::FillRect`](crate::DrawCommand::FillRect) commands that a
    /// clip cut, in window-logical pixels, each after the number of its command
    /// and in the order of those numbers.
    ///
    /// Such a command holds only what is left of its rectangle, and no clip.
    /// Every other command keeps its geometry whole beside its clip. The clip
    /// can be one the component drew under or one of its ancestors'. A rectangle
    /// too large to have window coordinates is left out.
    #[must_use]
    pub fn unclipped_rects(&self) -> &[(usize, Rect)] {
        &self.unclipped_rects
    }

    /// The whole rectangle of the drawing command numbered `draw`, or `None`
    /// when no clip cut it or it is no `FillRect`. A binary search.
    #[must_use]
    pub fn unclipped_rect(&self, draw: usize) -> Option<Rect> {
        let found = self
            .unclipped_rects
            .binary_search_by_key(&draw, |(at, _)| *at);
        found.ok().map(|index| self.unclipped_rects[index].1)
    }

    /// The visible components of the painted window that layout has placed, in
    /// the order of their [`id`](PresentedComponent::id), which is not the order
    /// they are drawn in.
    ///
    /// It has every component that a run names, and those that draw nothing:
    /// layout containers and what is scrolled out of view.
    #[must_use]
    pub fn components(&self) -> &[PresentedComponent] {
        &self.components
    }

    /// The component numbered `id`, or `None` when it was not presented. A
    /// binary search.
    #[must_use]
    pub fn component(&self, id: u64) -> Option<&PresentedComponent> {
        let found = self
            .components
            .binary_search_by_key(&id, |component| component.id);
        found.ok().map(|index| &self.components[index])
    }
}

/// The origins of a scene while it is composed.
#[derive(Debug, Default)]
pub(crate) struct OriginsBuilder {
    origins: PaintOrigins,
    /// How many drawing commands the runs cover.
    draws: usize,
}

impl OriginsBuilder {
    /// Adds the next drawing command, with its whole rectangle when a clip cut
    /// it.
    pub(crate) fn push(&mut self, origin: OriginRun, unclipped: Option<Rect>) {
        if let Some(rect) = unclipped {
            self.origins.unclipped_rects.push((self.draws, rect));
        }
        self.draws += 1;
        if let Some(last) = self.origins.runs.last_mut()
            && (OriginRun { count: 1, ..*last }) == origin
            && last.count < u32::MAX
        {
            last.count += 1;
        } else {
            self.origins.runs.push(origin);
        }
    }

    /// Takes back the last `count` drawing commands.
    pub(crate) fn discard(&mut self, count: usize) {
        self.draws -= count;
        let cut = &mut self.origins.unclipped_rects;
        while cut.pop_if(|(at, _)| *at >= self.draws).is_some() {}
        let mut rest = count;
        while let Some(last) = self.origins.runs.last_mut().filter(|_| rest > 0) {
            let taken = rest.min(last.count as usize);
            rest -= taken;
            last.count -= taken as u32;
            self.origins.runs.pop_if(|last| last.count == 0);
        }
    }

    pub(crate) fn finish(self, components: Vec<PresentedComponent>) -> PaintOrigins {
        PaintOrigins {
            components,
            ..self.origins
        }
    }
}

/// What one component's recorded commands are, kept beside them.
#[derive(Debug, Default)]
pub(crate) struct RecordedOrigins {
    /// The part now drawn.
    current: Option<PaintPart>,
    /// Where the part changes: each holds from its command to the next one's.
    /// Before the first there is none.
    parts: Vec<(usize, Option<PaintPart>)>,
    /// The whole rectangles of the fills that the component's own clip cut.
    unclipped: Vec<(usize, Rect)>,
}

impl RecordedOrigins {
    /// Draws `part` from the command `at` on, after which nothing is recorded:
    /// what was noted for later commands belongs to ones that were taken back.
    fn continue_as(&mut self, at: usize, part: Option<PaintPart>) {
        while self.parts.pop_if(|(from, _)| *from >= at).is_some() {}
        while self.unclipped.pop_if(|(index, _)| *index >= at).is_some() {}
        self.current = part;
        if self.parts.last().and_then(|(_, last)| *last) != part {
            self.parts.push((at, part));
        }
    }

    /// The part of the command `index`.
    pub(crate) fn part(&self, index: usize) -> Option<PaintPart> {
        let after = self.parts.partition_point(|(from, _)| *from <= index);
        self.parts[..after].last().and_then(|(_, part)| *part)
    }

    /// The whole rectangle of the command `index`, if the component's own clip
    /// cut it.
    pub(crate) fn unclipped(&self, index: usize) -> Option<Rect> {
        let found = self.unclipped.binary_search_by_key(&index, |(at, _)| *at);
        found.ok().map(|index| self.unclipped[index].1)
    }
}

impl Painter {
    /// Records what `draw` draws as `part` of this component, for a host that
    /// asks for it with
    /// [`Runtime::paint_attributed`](crate::Runtime::paint_attributed).
    ///
    /// The drawing itself stays the same, and a part changes nothing in
    /// [`Runtime::paint`](crate::Runtime::paint). Parts can be nested, and the
    /// innermost is then the one recorded. A part ends with `draw`, also when
    /// it returns an error or panics, so it never reaches the foreground pass
    /// or a sibling. Draw content such as text, icons and focus rings outside
    /// it.
    ///
    /// ```
    /// use pert_ui_runtime::{DrawError, PaintPart, PaintRole, Painter, Rect, TextStyle};
    ///
    /// fn paint_button(p: &mut Painter, caption: &str) -> Result<(), DrawError> {
    ///     let bounds = Rect::from_size(p.size());
    ///     p.with_part(PaintPart::Frame, |p| {
    ///         p.control_frame(bounds, PaintRole::ButtonFrame, false)
    ///     })?;
    ///     let color = p.color(pert_ui_runtime::ColorRole::OnButton);
    ///     p.text(caption, None, TextStyle::Body)?
    ///         .paint(p, pert_ui_runtime::Point::new(8.0, 4.0)?, color)
    /// }
    /// ```
    pub fn with_part<T>(&mut self, part: PaintPart, draw: impl FnOnce(&mut Self) -> T) -> T {
        if self.origins.is_none() {
            return draw(self);
        }
        self.within_part(part, draw)
    }

    /// The part now drawn.
    pub(super) fn current_part(&self) -> Option<PaintPart> {
        self.origins.as_ref().and_then(|origins| origins.current)
    }

    /// Draws `part` from the next command on, and forgets what was noted for
    /// commands that were taken back.
    pub(super) fn continue_as(&mut self, part: Option<PaintPart>) {
        if let Some(origins) = &mut self.origins {
            origins.continue_as(self.list.len(), part);
        }
    }

    /// Notes that the next command is what a clip left of `rect`.
    pub(super) fn note_unclipped(&mut self, rect: Rect) {
        if let Some(origins) = &mut self.origins {
            origins.unclipped.push((self.list.len(), rect));
        }
    }
}

#[cfg(test)]
mod tests;
