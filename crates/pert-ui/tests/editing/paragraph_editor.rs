//! A string-backed consumer built entirely on the headless facade.
//! This fixture accepts ASCII and LF and extends a selection to the right.
use pert_ui::{testing::HostIntegration, *};
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Line {
    start: usize,
    len: usize,
    y: f32,
    layout: ParagraphLayout,
}
struct Editor {
    text: Rc<RefCell<String>>,
    lines: RefCell<Vec<Line>>,
    anchor: usize,
    focus: usize,
    affinity: CaretAffinity,
    scroll: f32,
}
impl Component for Editor {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(240., 80.)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let mut lines = self.lines.borrow_mut();
        lines.clear();
        let mut start = 0;
        let mut y = -self.scroll;
        for text in self.text.borrow().split('\n') {
            let layout = cx.measurement().paragraph(
                text,
                Some(240.),
                TextStyle::Monospace,
                ParagraphDirection::LeftToRight,
            )?;
            let h = layout.size().height();
            lines.push(Line {
                start,
                len: text.len(),
                y,
                layout,
            });
            start += text.len() + 1;
            y += h;
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let viewport = Rect::new(0., 0., 240., 80.)?;
        p.with_clip(viewport, |p| -> Result<(), DrawError> {
            for line in self.lines.borrow().iter() {
                let at = |b: usize| b.saturating_sub(line.start).min(line.len);
                let selection = line
                    .layout
                    .selection(at(self.anchor), at(self.focus))
                    .map_err(RuntimeError::from)?;
                if !selection.byte_range().is_empty() {
                    for rect in line.layout.rectangles(selection)? {
                        let [x, y, w, h] = rect.values();
                        p.fill_rect(
                            Rect::new(x, y + line.y, w, h)?,
                            p.color(ColorRole::TextSelection),
                        );
                    }
                }
                line.layout.paint(
                    p,
                    Point::new(0., line.y)?,
                    viewport,
                    p.color(ColorRole::OnSurface),
                )?;
            }
            Ok(())
        })
    }
    fn text_input_state(&self) -> Option<TextInputState> {
        let lines = self.lines.borrow();
        let line = lines
            .iter()
            .find(|line| self.focus <= line.start + line.len)?;
        let at = self.focus - line.start;
        let selection = line.layout.at_byte(at, self.affinity).ok()?;
        let [x, y, w, h] = line.layout.caret(selection).ok()?.values();
        Some(TextInputState {
            session: 1,
            caret: Rect::new(
                x.clamp(0., 239.),
                (y + line.y).clamp(0., (80. - h).max(0.)),
                w.min(1.),
                h.min(80.),
            )
            .ok()?,
        })
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match e.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                let Some(pt) = cx.to_local(e.position()) else {
                    return Ok(InputOutcome::Ignored);
                };
                let lines = self.lines.borrow();
                let Some(line) = lines
                    .iter()
                    .find(|l| l.y + l.layout.size().height() > pt.y())
                    .or_else(|| lines.last())
                else {
                    return Ok(InputOutcome::Ignored);
                };
                let local = line.layout.at_point(Point::new(pt.x(), pt.y() - line.y)?);
                self.affinity = local.affinity();
                self.focus = line.start + local.focus_byte();
                self.anchor = self.focus;
            }
            PointerKind::Scroll(delta) => self.scroll = (self.scroll + delta.y()).max(0.),
            _ => return Ok(InputOutcome::Ignored),
        }
        cx.invalidate(Invalidation::Layout);
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if e.transition != KeyTransition::Pressed || e.code != KeyCode::ArrowRight {
            return Ok(InputOutcome::Ignored);
        }
        let lines = self.lines.borrow();
        let Some(line) = lines.iter().find(|l| self.focus <= l.start + l.len) else {
            return Ok(InputOutcome::Ignored);
        };
        let at = self.focus - line.start;
        if at == line.len {
            self.focus = (self.focus + 1).min(self.text.borrow().len());
            self.affinity = CaretAffinity::Downstream;
        } else {
            let next = line.layout.moved(
                line.layout.at_byte(at, self.affinity)?,
                TextMovement::Right,
                SelectionExtension::Collapse,
            );
            self.focus = line.start + next.focus_byte();
            self.affinity = next.affinity();
        }
        cx.invalidate(Invalidation::Layout);
        Ok(InputOutcome::Handled)
    }
    fn text_input(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        if !text.bytes().all(|c| c == b'\n' || (32..127).contains(&c)) {
            return Ok(());
        }
        let start = self.anchor.min(self.focus);
        let mut next = self.text.borrow().clone();
        next.replace_range(start..self.anchor.max(self.focus), text);
        if next
            .split('\n')
            .any(|line| line.len() > TextEditError::MAX_TEXT_BYTES)
        {
            return Ok(());
        }
        *self.text.borrow_mut() = next;
        self.anchor = start + text.len();
        self.focus = self.anchor;
        self.affinity = CaretAffinity::Downstream;
        self.lines.get_mut().clear();
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
}

#[test]
fn string_editor_selects_across_lf_and_scrolls_tiles() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(240., 80., 2.)?)?;
    let text = Rc::new(RefCell::new(format!("a\nb\n{}", "line ".repeat(3000))));
    let id = ui.mount_tree(Element::new(
        "editor",
        Editor {
            text: text.clone(),
            lines: RefCell::default(),
            focus: 0,
            affinity: CaretAffinity::Downstream,
            anchor: 0,
            scroll: 0.,
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.focus(&id)?;
    ui.pointer_input(PointerEvent::new(
        Point::new(1., 2.)?,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    ui.pointer_input(PointerEvent::new(
        Point::new(1., 2.)?,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    for _ in 0..3 {
        ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
        ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    }
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    let y = ui.text_input_state().unwrap().1.caret.y();
    assert!(y > 10.);
    ui.pointer_input(PointerEvent::new(
        Point::new(2., 2.)?,
        PointerKind::Scroll(Point::new(0., 10.)?),
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    assert_eq!(ui.text_input_state().unwrap().1.caret.y(), y - 10.);
    ui.text_input("x")?;
    ui.flush(Duration::ZERO)?;
    ui.paint()?;
    assert!(text.borrow().starts_with("x\nline "));
    Ok(())
}
