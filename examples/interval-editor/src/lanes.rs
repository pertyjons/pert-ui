//! Lane names are ordinary focusable controls. The grid retains its full
//! width so both time axes, the rulers and the velocity row stay aligned.
use crate::{Editor, Hit, LANE_HEIGHT, Result, View, geometry::GUTTER};
use pert_ui::{
    Align, Button, Column, Container, Each, IntoElement, RichText, Runtime, ScrollArea, TextSpan,
    component::*,
};
use std::rc::Rc;

// Keep the focus ring and hover fill clear of the lane color stripe.
const INSET: f32 = 7.;
const NAME_WIDTH: f32 = GUTTER - 1. - INSET;

struct LanePanel(Vec<Element>);

impl Component for LanePanel {
    fn stacks_children(&self) -> bool {
        true
    }
    fn child_stacking_priority(&self, key: &str) -> i32 {
        i32::from(key == "lane-headers")
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }

    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size> {
        for index in 0..cx.len() {
            if cx.key(index)? == "lanes" {
                return cx.measure(index, space);
            }
        }
        Ok(Size::ZERO)
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result {
        for index in 0..cx.len() {
            let bounds = if cx.measurement().key(index)? == "lane-headers" {
                let x = INSET.min(size.width());
                Rect::new(x, 0., (size.width() - x).min(NAME_WIDTH), size.height())?
            } else {
                Rect::from_size(size)
            };
            cx.place(index, bounds)?;
        }
        Ok(())
    }
}

impl Editor {
    pub(super) fn lane_panel(self: &Rc<Self>, ui: &Runtime) -> Result<Element> {
        let offset = ui.signal(Length::ZERO);
        let grid = self.grid(View::Lanes)?.vertical_position(offset.clone());
        let rows = self
            .lanes
            .map(|snapshot| snapshot.sheet.rows.as_ref().clone())?;
        let app = self.clone();
        let size = Size::new(NAME_WIDTH, LANE_HEIGHT)?;
        let limits = SizeLimits::new(Size::new(0., LANE_HEIGHT)?, Constraints::bounded(size))?;
        let names = Each::new(
            rows,
            |row| format!("lane-{}", row.id.0),
            move |_, row| {
                let id = row.id;
                let app = app.clone();
                let caption =
                    RichText::new().span(TextSpan::new(row.name.clone()).style(TextStyle::Caption));
                let button = Button::new(caption, move |_| {
                    // Resolve membership at activation, including after a reorder.
                    let sheet = app.lanes.get()?.sheet;
                    let selection = sheet
                        .intervals
                        .iter()
                        .filter(|item| item.row == id)
                        .map(|item| item.id)
                        .collect();
                    app.selected_lanes.set(selection)?;
                    app.describe(View::Lanes, Hit::Gutter(id))
                })
                .frameless();
                Container::new(Element::new("select", button))
                    .preferred_size(size)
                    .size_limits(limits)
            },
        )
        .within(|buttons| {
            Column::new(buttons)
                .gap(0)
                .align(Align::Stretch)
                .key("buttons")
        });
        let headers = ScrollArea::new(names.key("names"))
            .vertical_position(offset)
            .show_scrollbars(false);
        Ok(Element::new(
            "arrangement",
            LanePanel(vec![
                Element::new("lanes", grid),
                Element::new("lane-headers", headers),
            ]),
        ))
    }
}
