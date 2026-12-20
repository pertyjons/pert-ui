//! The editor owns the list so navigating it never transfers text focus.
use super::*;

pub(super) type Provider = Box<dyn Fn(&TextDocument, usize, &str) -> Vec<String>>;

impl Document {
    /// Offers word completions in an editable document. Off by default. The
    /// last provider wins. A viewer never calls it.
    ///
    /// The provider runs synchronously on the UI thread in the input, after
    /// committed typing (outside IME composition), after Backspace with the
    /// list open, or on primary modifier + Space. Keep it fast and side-effect
    /// free. It receives the current snapshot, caret byte offset and prefix
    /// of alphanumeric or underscore graphemes immediately before the caret.
    /// Automatic requests require a nonempty prefix. The shortcut also works
    /// with an empty prefix. Neither runs inside a word or with selected text.
    ///
    /// Return full single-line strings in preference order. The first eight
    /// distinct, valid, case-sensitive extensions of the prefix are offered.
    /// Up and Down cycle, Escape dismisses, and Enter or a primary press
    /// inserts just the suffix as one ordinary undoable edit. Input that
    /// moves the caret, scrolling, focus loss, preedit, redescription, a new
    /// revision or revoked edit permission closes the list. The list fits
    /// above or below the caret inside the editor and needs room for one row.
    /// Long labels use a middle ellipsis. Inspection exposes only the zero-based
    /// `completion_index` while the list is visible. Results are local to the
    /// current request. A rejected edit leaves the document unchanged.
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::document::{Document, TextDocument};
    /// let mut ui = Runtime::new();
    /// ui.set_viewport(Viewport::new(320., 160., 1.)?)?;
    /// let text = ui.signal(TextDocument::new("")?);
    /// let editor = Document::edit(text.clone()).completions(|_, _, prefix| {
    ///     ["print", "println"].into_iter().filter(|s| s.starts_with(prefix))
    ///         .map(String::from).collect()
    /// });
    /// let id = ui.mount_tree(Element::new("editor", editor))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.text_input("pri")?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
    /// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
    /// assert_eq!(text.get()?.to_string(), "print");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn completions(
        mut self,
        provider: impl Fn(&TextDocument, usize, &str) -> Vec<String> + 'static,
    ) -> Self {
        self.0.provider = Some(Box::new(provider));
        self
    }
}

pub(super) struct List {
    words: Vec<String>,
    prefix: usize,
    selected: usize,
    popup: RefCell<Option<Popup>>,
}

fn word(g: &str) -> bool {
    g.starts_with(|c: char| c == '_' || c.is_alphanumeric())
}

impl Control {
    pub(super) fn suggest(
        &mut self,
        cx: &EventContext,
        explicit: bool,
    ) -> Result<(), RuntimeError> {
        let (Some(provider), Some(doc)) = (&self.provider, &self.doc) else {
            return Ok(());
        };
        if self.composing
            || self.dragging
            || self.thumb.is_some()
            || self.menu.visible()
            || !self.selection.range().is_empty()
            || !self.can_write()?
        {
            return Ok(());
        }
        let at = self.selection.focus;
        let (i, k) = doc.tree.locate(at);
        let line = doc.tree.line(i);
        if line[k..].graphemes(true).next().is_some_and(word) {
            return Ok(());
        }
        let before = &line[..k];
        let length: usize = before
            .graphemes(true)
            .rev()
            .take_while(|g| word(g))
            .map(str::len)
            .sum();
        if length == 0 && !explicit {
            return Ok(());
        }
        let prefix = &before[k - length..];
        let mut words = Vec::new();
        for candidate in provider(doc, at, prefix) {
            if let Some(suffix) = candidate.strip_prefix(prefix)
                && !suffix.is_empty()
                && !candidate.contains(['\n', '\t'])
                && TextDocument::validate(
                    suffix,
                    doc.len(),
                    doc.paragraph_count() - 1,
                    k,
                    line.len() - k,
                )
                .is_ok()
                && !words.contains(&candidate)
            {
                words.push(candidate);
                if words.len() == 8 {
                    break;
                }
            }
        }
        if !words.is_empty() {
            self.list = Some(List {
                words,
                prefix: length,
                selected: 0,
                popup: RefCell::default(),
            });
            self.view.get_mut().reveal = true;
            cx.invalidate(Invalidation::Layout);
        }
        Ok(())
    }

    pub(super) fn dismiss_list(&mut self, cx: &EventContext) {
        if self.list.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn complete(&mut self, cx: &EventContext, index: usize) -> Result<(), RuntimeError> {
        if let Some(list) = self.list.take() {
            cx.invalidate(Invalidation::Paint);
            self.replace(
                cx,
                self.selection.range(),
                &list.words[index][list.prefix..],
            )?;
        }
        Ok(())
    }

    pub(super) fn list_key(
        &mut self,
        cx: &EventContext,
        e: KeyEvent,
    ) -> Result<bool, RuntimeError> {
        let m = cx.modifiers();
        if e.code == KeyCode::Space
            && m.primary()
            && !m.shift
            && !m.alt
            && !(m.super_key && m.control)
            && self.provider.is_some()
            && self.can_write()?
            && !self.composing
        {
            self.dismiss_list(cx);
            self.suggest(cx, true)?;
            return Ok(true);
        }
        let Some(list) = &mut self.list else {
            return Ok(false);
        };
        if !m.control && !m.alt && !m.super_key && !m.shift && list.popup.get_mut().is_some() {
            let count = list.words.len();
            match e.code {
                KeyCode::ArrowDown => list.selected = (list.selected + 1) % count,
                KeyCode::ArrowUp => list.selected = (list.selected + count - 1) % count,
                KeyCode::Enter => {
                    let index = list.selected;
                    self.complete(cx, index)?;
                    return Ok(true);
                }
                KeyCode::Escape => self.list = None,
                _ => return Ok(false),
            }
            cx.invalidate(Invalidation::Paint);
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn list_pointer(
        &mut self,
        cx: &EventContext,
        e: PointerEvent,
        p: Point,
    ) -> Result<bool, RuntimeError> {
        if let Some(list) = &self.list
            && matches!(e.kind(), PointerKind::Press(PointerButton::Primary))
            && !e.is_outside()
            && let Some(index) = list.hit(p)
        {
            self.complete(cx, index)?;
            return Ok(true);
        }
        if matches!(e.kind(), PointerKind::Press(_) | PointerKind::Scroll(_)) {
            self.dismiss_list(cx);
        }
        Ok(false)
    }
}

struct Popup {
    bounds: Rect,
    labels: Vec<TextLayout>,
    rows: usize,
    height: f32,
}

impl List {
    pub(super) fn selected(&self) -> Option<usize> {
        self.popup.borrow().as_ref().map(|_| self.selected)
    }

    pub(super) fn arrange(
        &self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<(), RuntimeError> {
        *self.popup.borrow_mut() = self.prepare(cx, v, style)?;
        Ok(())
    }

    fn prepare(
        &self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<Option<Popup>, RuntimeError> {
        let Some(c) = v.caret else { return Ok(None) };
        let width = (v.size.width() - v.lane).min(260.);
        let height = c.height().max(18.) + 6.;
        let below = v.size.height() - c.y() - c.height();
        let above = c.y();
        if width < 24. || below < -0.5 || above < -0.5 {
            return Ok(None);
        }
        let rows = self.words.len().min((above.max(below) / height) as usize);
        if rows == 0 {
            return Ok(None);
        }
        let h = height * rows as f32;
        let y = if below >= h {
            c.y() + c.height()
        } else {
            above - h
        };
        let labels = self
            .words
            .iter()
            .map(|word| {
                cx.fitted_text(word, width - 14., style, TextOverflow::MiddleEllipsis)
                    .map(|fit| fit.into_layout())
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(Popup {
            bounds: Rect::new(
                c.x().clamp(0., (v.size.width() - v.lane - width).max(0.)),
                y,
                width,
                h,
            )?,
            labels,
            rows,
            height,
        }))
    }

    fn first(&self, menu: &Popup) -> usize {
        self.selected.saturating_sub(menu.rows - 1)
    }

    pub(super) fn hit(&self, p: Point) -> Option<usize> {
        let popup = self.popup.borrow();
        let menu = popup.as_ref()?;
        menu.bounds.contains(p).then(|| {
            self.first(menu)
                + (((p.y() - menu.bounds.y()) / menu.height) as usize).min(menu.rows - 1)
        })
    }

    pub(super) fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let popup = self.popup.borrow();
        let Some(menu) = popup.as_ref() else {
            return Ok(());
        };
        let b = menu.bounds;
        p.fill_rect(b, p.color(ColorRole::Outline));
        for row in 0..menu.rows {
            let index = self.first(menu) + row;
            let area = Rect::new(
                b.x() + 1.,
                b.y() + row as f32 * menu.height + 1.,
                b.width() - 2.,
                menu.height - 2.,
            )?;
            let (bg, fg) = if index == self.selected {
                (ColorRole::Primary, ColorRole::OnPrimary)
            } else {
                (ColorRole::SurfaceContainer, ColorRole::OnSurface)
            };
            p.fill_rect(area, p.color(bg));
            p.with_clip(area, |p| -> Result<(), DrawError> {
                let text = &menu.labels[index];
                text.paint(
                    p,
                    Point::new(area.x() + 6., area.center().y() - text.size().height() / 2.)?,
                    p.color(fg),
                )?;
                Ok(())
            })?;
        }
        Ok(())
    }
}
