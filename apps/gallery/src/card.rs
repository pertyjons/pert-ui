//! The frames every example is shown in: the page's sheet, the card with its
//! source, the workbench and the short explanation that unfolds.
use crate::code::{CodePanel, listing};
use crate::gallery::label;
use pert_ui::DescribeContext;
use pert_ui::component::*;
use pert_ui::prelude::*;
use std::{panic::Location, rc::Rc};

/// How wide a page's content grows; longer lines are hard to read.
const PAGE_WIDTH: f32 = 960.0;

/// Children below each other, all as wide as the space up to a limit, so that
/// the cards on a page line up.
pub(crate) struct Sheet {
    children: Vec<Element>,
    widest: f32,
    gap: MetricRole,
}
impl Sheet {
    pub(crate) fn new(children: impl IntoIterator<Item = Element>) -> Self {
        Self {
            children: children.into_iter().collect(),
            widest: PAGE_WIDTH,
            gap: MetricRole::SectionGap,
        }
    }
    /// Limits nothing: the children get all the width there is.
    pub(crate) fn full(mut self) -> Self {
        self.widest = f32::MAX;
        self
    }
    pub(crate) fn gap(mut self, gap: MetricRole) -> Self {
        self.gap = gap;
        self
    }
    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        space: Constraints,
    ) -> Result<Vec<Rect>, RuntimeError> {
        let gap = cx.metric(self.gap);
        let mut placed = Vec::new();
        let mut y = 0.0;
        for index in 0..cx.len() {
            let least = cx.limits(index)?.minimum().width();
            let width = space.width().map(|width| width.min(self.widest).max(least));
            let size = cx.measure(index, Constraints::new(width, None)?)?;
            let rect = Rect::new(0.0, y, width.unwrap_or(size.width()), size.height())?;
            // A child that shows nothing leaves no gap behind.
            if size.height() > 0.0 {
                y += size.height() + gap;
            }
            placed.push(rect);
        }
        Ok(placed)
    }
}
impl Component for Sheet {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let mut width: f32 = 0.0;
        for index in 0..cx.len() {
            width = width.max(cx.limits(index)?.minimum().width());
        }
        Ok(SizeLimits::at_least(Size::new(width, 0.0)?))
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let placed = self.placements(cx, space)?;
        let right = placed.iter().map(|r| r.x() + r.width()).fold(0.0, f32::max);
        let bottom = placed
            .iter()
            .map(|r| r.y() + r.height())
            .fold(0.0, f32::max);
        Ok(Size::new(right, bottom)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let space = Constraints::new(Some(size.width()), None)?;
        for (index, rect) in self
            .placements(cx.measurement(), space)?
            .into_iter()
            .enumerate()
        {
            cx.place(index, rect)?;
        }
        Ok(())
    }
}

/// Two elements beside each other, or the first above the second where both do
/// not fit. The list keeps its width and the detail takes the rest.
pub(crate) struct Beside {
    children: Vec<Element>,
    list: f32,
    detail: f32,
    detail_first: bool,
}
impl Beside {
    /// The width of the list, and the least the detail gets beside it.
    pub(crate) fn new(list: Element, list_width: f32, detail: Element, least: f32) -> Self {
        Self {
            children: vec![list, detail],
            list: list_width,
            detail: least,
            detail_first: false,
        }
    }

    /// Put the detail before the list in both layout and keyboard order.
    pub(crate) fn detail_first(mut self) -> Self {
        if !self.detail_first {
            self.children.swap(0, 1);
        }
        self.detail_first = true;
        self
    }

    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        width: Option<f32>,
    ) -> Result<Vec<Rect>, RuntimeError> {
        let gap = cx.metric(MetricRole::SectionGap);
        let beside = self.list + gap + self.detail;
        let width = width.unwrap_or(beside);
        let size = |index, width: f32| cx.measure(index, Constraints::new(Some(width), None)?);
        if width < beside {
            let first = size(0, width)?;
            let second = size(1, width)?;
            return Ok(vec![
                Rect::new(0., 0., width, first.height())?,
                Rect::new(0., first.height() + gap, width, second.height())?,
            ]);
        }
        let rest = width - self.list - gap;
        let (first, second) = if self.detail_first {
            (rest, self.list)
        } else {
            (self.list, rest)
        };
        Ok(vec![
            Rect::new(0., 0., first, size(0, first)?.height())?,
            Rect::new(first + gap, 0., second, size(1, second)?.height())?,
        ])
    }
}
impl Component for Beside {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    // Stacked is always possible, so the wider child decides.
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let mut width: f32 = 0.;
        for index in 0..cx.len() {
            width = width.max(cx.limits(index)?.minimum().width());
        }
        Ok(SizeLimits::at_least(Size::new(width, 0.)?))
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let placed = self.placements(cx, space.width())?;
        let right = placed.iter().map(|r| r.x() + r.width()).fold(0., f32::max);
        let bottom = placed.iter().map(|r| r.y() + r.height()).fold(0., f32::max);
        Ok(Size::new(right, bottom)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        for (index, rect) in self
            .placements(cx.measurement(), Some(size.width()))?
            .into_iter()
            .enumerate()
        {
            cx.place(index, rect)?;
        }
        Ok(())
    }
}

/// The places of the cards made on this thread, so that a test can read every
/// listing without unfolding it.
#[cfg(test)]
pub(crate) mod places {
    use std::{cell::RefCell, panic::Location};
    thread_local! {
        static PLACES: RefCell<Vec<&'static Location<'static>>> = RefCell::default();
    }
    pub(super) fn add(place: &'static Location<'static>) {
        PLACES.with_borrow_mut(|places| places.push(place));
    }
    pub(crate) fn take() -> Vec<&'static Location<'static>> {
        PLACES.take()
    }
}

/// The header that unfolds the listing of the card made at `place`.
fn source_code(place: &'static Location<'static>) -> Element {
    #[cfg(test)]
    places::add(place);
    let panel = CodePanel::new(move || listing(place).unwrap_or_default());
    let title = RichText::new()
        .span(
            TextSpan::new("</>")
                .style(TextStyle::MonospaceCaption)
                .color_role(ColorRole::Muted),
        )
        .span(
            TextSpan::new(" Code")
                .style(TextStyle::Caption)
                .color_role(ColorRole::Muted),
        );
    Collapsible::new(title, panel.key("listing"))
        .persist(false)
        .key("source-code")
        .with_searchable(false)
}

/// An example in a titled card that unfolds the source it was built from. The
/// listing is found through the caller's place in the source, so it cannot
/// fall behind what the card shows.
#[track_caller]
pub(crate) fn section(
    key: &str,
    title: &str,
    children: impl IntoIterator<Item = Element>,
) -> Element {
    let source = source_code(Location::caller());
    let content = Column::new(children.into_iter().chain([source])).key("content");
    Group::titled(title, content).key(key)
}

/// A [`section`] that adds nothing to the addresses of what it frames, for
/// examples that were addressed before they had a frame.
#[track_caller]
pub(crate) fn frame(
    key: &str,
    title: &str,
    children: impl IntoIterator<Item = Element>,
) -> Element {
    let source = source_code(Location::caller());
    let content = Sheet::new(children.into_iter().chain([source]))
        .full()
        .gap(MetricRole::ItemGap);
    Group::titled(title, content.key("content").structural())
        .key(key)
        .structural()
}

/// A titled card without source, for the gallery's own tools.
pub(crate) fn panel(
    key: &str,
    title: &str,
    children: impl IntoIterator<Item = Element>,
) -> Element {
    Group::titled(title, Column::new(children).key("content")).key(key)
}

/// A page as wide as its window, for tools that use the room.
pub(crate) fn wide_page(children: impl IntoIterator<Item = Element>) -> Element {
    Container::new(Sheet::new(children).full().key("sections"))
        .padding(MetricRole::ContentMargin)
        .key("page")
}

/// A page's cards below each other.
pub(crate) fn page(children: impl IntoIterator<Item = Element>) -> Element {
    Container::new(Sheet::new(children).key("sections"))
        .padding(MetricRole::ContentMargin)
        .key("page")
}

/// The title of a disclosure the gallery adds beside an example, small and
/// muted so that it is not mistaken for one of the example's own sections.
pub(crate) fn aside_title(text: &str) -> RichText {
    RichText::new().span(
        TextSpan::new(text)
            .style(TextStyle::Caption)
            .color_role(ColorRole::Muted),
    )
}

/// What an example shows: as many whole sentences as fit in a short
/// paragraph, at least the first. Anything longer continues behind a header,
/// so that the example itself stays in view.
pub(crate) fn intro(key: &str, text: &str) -> Element {
    const SHORT: usize = 180;
    let split = (text.len() > SHORT)
        .then(|| {
            let ends = text.match_indices(". ").map(|(at, _)| at + 1);
            let fitting = ends.clone().take_while(|&at| at <= SHORT).last();
            fitting.or_else(|| ends.clone().next())
        })
        .flatten()
        .map(|at| text.split_at(at));
    match split {
        None => label(key, text),
        Some((first, rest)) => Column::new([
            label("lead", first),
            Collapsible::new(
                aside_title("How it works"),
                label("details", rest.trim_start()),
            )
            .leading_icon(Icon::Info)
            .persist(false)
            .key("more"),
        ])
        .key(key),
    }
}

/// A framed area as wide as its card and `height` logical pixels tall
/// inside the frame, where an example shows how it uses the space it gets.
/// The frame adds nothing to the addresses of what it holds.
pub(crate) fn stage(key: &str, height: u16, child: Element) -> Element {
    let framed = Container::new(child)
        .padding(STAGE_PADDING)
        .background_role(ColorRole::SurfaceContainer)
        .border_role(ColorRole::PanelBorder)
        .key("stage-frame")
        .structural();
    Element::new(
        key,
        FixedHeight {
            children: vec![framed],
            height: f32::from(height),
        },
    )
}
const STAGE_PADDING: MetricRole = MetricRole::ItemGap;

/// Its one child as wide as the space and a fixed height plus the stage's
/// padding.
struct FixedHeight {
    children: Vec<Element>,
    height: f32,
}
impl FixedHeight {
    fn outer(&self, cx: &MeasureContext<'_>) -> f32 {
        self.height + 2.0 * cx.metric(STAGE_PADDING)
    }
}
impl Component for FixedHeight {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let least = cx.limits(0)?.minimum().width();
        Ok(SizeLimits::at_least(Size::new(least, self.outer(cx))?))
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        const UNBOUNDED: f32 = 640.0;
        Ok(Size::new(
            space.width().unwrap_or(UNBOUNDED),
            self.outer(cx),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        cx.place(0, Rect::from_size(size))
    }
}

/// A control in a workbench with its name above it.
pub(crate) fn choose(title: &str, control: Element) -> Element {
    let key = format!("bench-{}", title.to_lowercase().replace(' ', "-"));
    Field::new(control).label(title).key(key)
}

/// One of a few named values in a workbench.
pub(crate) fn pick(
    ui: &Runtime,
    title: &str,
    value: &Signal<&'static str>,
    options: &[(&'static str, &'static str)],
) -> Result<Element, RuntimeError> {
    let choices: Vec<_> = options
        .iter()
        .map(|(value, name)| Choice::new(*value, *name))
        .collect();
    let control: Element = if options.len() > 3 {
        Select::new(ui, value, choices)?.key("control")
    } else {
        SegmentedControl::new(value, choices)?.key("control")
    };
    Ok(choose(title, control))
}

/// On or off in a workbench.
pub(crate) fn switch(title: &str, value: &Signal<bool>) -> Element {
    let key = format!("bench-{}", title.to_lowercase().replace(' ', "-"));
    Checkbox::new(value, title).key(key)
}

/// Shows an error where a described element was expected.
pub(crate) fn described(key: &str, element: Result<Element, RuntimeError>) -> Element {
    element.unwrap_or_else(|error| label(key, format!("Not possible: {error}")))
}

/// A component to try out: its options beside a live preview and the code that
/// builds exactly what the preview shows.
pub(crate) struct Bench {
    pub(crate) key: &'static str,
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
    pub(crate) options: Vec<Element>,
    /// Shown below the preview, such as the value the control edits.
    pub(crate) result: Option<Element>,
    /// The preview gets the whole stage instead of its middle.
    pub(crate) fill: bool,
}
impl Bench {
    pub(crate) fn show<T: Clone + 'static>(
        self,
        state: ReadSignal<T>,
        preview: impl Fn(&DescribeContext<'_>, &T) -> Element + 'static,
        code: impl Fn(&T) -> String + 'static,
    ) -> Result<Element, RuntimeError> {
        let code = state.map(code)?;
        let revision = Rc::new(std::cell::Cell::new(0_u32));
        // A fresh key per description: an option may change what the control
        // is made from, and then it is another control.
        let preview = Dynamic::new(state, move |cx, state| {
            revision.set(revision.get().wrapping_add(1));
            let element = preview(cx, state);
            Container::new(element).key(format!("shown-{}", revision.get()))
        })
        .key("bench-preview")
        .structural();
        let stage = Stage {
            children: vec![preview],
            fill: self.fill,
        };
        let mut shown = Container::new(stage.key("bench-stage"));
        // Layouts are shown with tiles, which have this background themselves.
        if !self.fill {
            shown = shown.background_role(ColorRole::SurfaceContainer);
        }
        let shown = shown
            .padding(MetricRole::GroupPadding)
            .border_role(ColorRole::PanelBorder)
            .key("bench-frame");
        let mut detail = vec![shown];
        detail.extend(self.result);
        detail.push(
            CodePanel::bound(code)
                .key("bench-code")
                .with_searchable(false),
        );
        let options = Column::new(
            std::iter::once(
                Label::new("Options")
                    .style(TextStyle::Caption)
                    .key("bench-options-title"),
            )
            .chain(self.options),
        )
        .key("bench-options");
        let detail = Sheet::new(detail)
            .full()
            .gap(MetricRole::ItemGap)
            .key("bench-detail");
        let body = Sheet::new([
            label("bench-about", self.about),
            Beside::new(options, 250.0, detail, 320.0).key("bench-body"),
        ])
        .full()
        .gap(MetricRole::ItemGap)
        .key("bench");
        Ok(Group::titled(self.title, body)
            .key(self.key)
            .with_searchable(false))
    }
}

/// The surface a workbench shows its control on, centered unless it fills,
/// over a faint grid of dots that marks the space the control is given.
struct Stage {
    children: Vec<Element>,
    fill: bool,
}
impl Stage {
    const HEIGHT: f32 = 80.0;
    /// The distance between dots and the side of one dot, in logical pixels.
    const PITCH: f32 = 16.0;
    const DOT: f32 = 2.0;
}
impl Component for Stage {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        cx.limits(0)
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let child = cx.measure(0, Constraints::new(space.width(), None)?)?;
        let width = space.width().unwrap_or(child.width());
        Ok(Size::new(width, child.height().max(Self::HEIGHT))?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if self.fill {
            return cx.place(0, Rect::from_size(size));
        }
        let child = cx.measure(0, Constraints::new(Some(size.width()), None)?)?;
        let width = child.width().min(size.width());
        let height = child.height().min(size.height());
        let x = ((size.width() - width) / 2.0).round();
        let y = ((size.height() - height) / 2.0).round();
        cx.place(0, Rect::new(x, y, width, height)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let bounds = painter.size();
        let dot = painter.color(ColorRole::Outline).scale_alpha(0.35)?;
        let (columns, rows) = (
            (bounds.width() / Self::PITCH).floor() as u32,
            (bounds.height() / Self::PITCH).floor() as u32,
        );
        // The grid is centred, so the dots keep an even margin at each edge.
        let left = (bounds.width() - columns as f32 * Self::PITCH + Self::PITCH - Self::DOT) / 2.0;
        let top = (bounds.height() - rows as f32 * Self::PITCH + Self::PITCH - Self::DOT) / 2.0;
        for row in 0..rows {
            for column in 0..columns {
                let x = left + column as f32 * Self::PITCH;
                let y = top + row as f32 * Self::PITCH;
                painter.fill_rect(Rect::new(x, y, Self::DOT, Self::DOT)?, dot);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui::{InspectValue, KeyAction, KeyCode, Viewport};
    use std::time::Duration;

    #[test]
    fn a_sheet_gives_every_card_the_same_width_up_to_its_limit() {
        for (window, expected) in [(500.0, 500.0), (1500.0, PAGE_WIDTH)] {
            let mut ui = crate::noto_runtime();
            ui.set_viewport(Viewport::new(window, 400.0, 1.0).unwrap())
                .unwrap();
            let cards = ["a", "b"].map(|key| Group::new(label("body", key)).key(key));
            let root = ui
                .mount_tree(ScrollArea::new(Sheet::new(cards).key("sheet")).key("root"))
                .unwrap();
            ui.flush(Duration::ZERO).unwrap();
            for key in ["a", "b"] {
                let card = ui.find(&root, &["sheet", key]).unwrap().unwrap();
                let width = ui.bounds(&card).unwrap().unwrap().width();
                assert!((width - expected).abs() < 20.0, "{key} is {width} wide");
            }
        }
    }

    #[test]
    fn a_long_introduction_shows_whole_sentences_and_continues_behind_a_header() {
        let long = format!(
            "First sentence. Second one. {}Final remark.",
            "More about it. ".repeat(20)
        );
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(600.0, 400.0, 1.0).unwrap())
            .unwrap();
        let root = ui
            .mount_tree(
                Column::new([intro("long", &long), intro("short", "Only this.")]).key("root"),
            )
            .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let shown = |ui: &Runtime| -> Vec<String> {
            ui.inspect()
                .components
                .into_iter()
                .filter(|component| component.visible)
                .filter_map(|component| match component.details.properties.get("text") {
                    Some(InspectValue::Text(text)) => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        };
        let before = shown(&ui);
        assert!(before.iter().any(|text| text == "Only this."), "{before:?}");
        let lead = before
            .iter()
            .find(|text| text.starts_with("First sentence. Second one."))
            .expect("the lead");
        assert!(lead.len() <= 180 && lead.ends_with('.'), "{lead}");
        // The rest is behind the header until it is opened, and none is lost.
        let hidden = |texts: &[String]| !texts.iter().any(|text| text.contains("Final remark."));
        assert!(hidden(&before), "{before:?}");
        let more = ui.find(&root, &["long", "more"]).unwrap().unwrap();
        ui.focus(&more).unwrap();
        for action in [KeyAction::Press, KeyAction::Release] {
            ui.key_input(KeyCode::Enter, action).unwrap();
        }
        ui.flush(Duration::ZERO).unwrap();
        let after = shown(&ui);
        assert!(!hidden(&after), "{after:?}");
        let rest = after
            .iter()
            .find(|text| text.ends_with("Final remark."))
            .expect("the rest");
        assert_eq!(format!("{lead} {rest}"), long);
    }
}
