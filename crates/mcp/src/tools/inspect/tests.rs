use super::*;
use pert_ui::{Button, Column, Element, Row};

fn seen(value: Value) -> Seen {
    Seen {
        id: 0,
        around: Vec::new(),
        place: 0,
        value,
        cut: Vec::new(),
    }
}

fn observation(records: Vec<Value>) -> Observation {
    Observation {
        id: 7,
        header: Map::new(),
        seeing: Arc::new(Seeing {
            filter: Filter::default(),
            sections: Sections {
                geometry: false,
                items: false,
                properties: false,
                paths: false,
            },
        }),
        seen: records.into_iter().map(seen).collect(),
        complete: true,
        changes: None,
    }
}

/// A page ends at the size limit, but always holds one component, so that
/// following the cursors ends.
#[test]
fn a_page_is_bounded_in_size_and_makes_progress() {
    let half = json!("x".repeat(PAGE_BYTES / 2));
    let large = json!("x".repeat(PAGE_BYTES * 2));
    let observation = observation(vec![half.clone(), large, half]);
    let mut start = 0;
    for expected in ["7-1", "7-2"] {
        let page = observation.page(start, PAGE);
        assert_eq!(
            page.structured["components"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(page.structured["next_cursor"], expected);
        let cursor = page.structured["next_cursor"]
            .as_str()
            .and_then(parse_cursor);
        (_, start) = cursor.expect("it is a cursor");
    }
    let last = observation.page(start, PAGE).structured;
    assert!(last.get("next_cursor").is_none());
    // A cursor that was made up finds nothing.
    let page = observation.page(usize::MAX, PAGE).structured;
    assert_eq!(page["components"], json!([]));
    assert!(page.get("next_cursor").is_none());
}

/// Every component has a place of its own, also a part without a path and what is
/// deeper than a path that is told. What is mounted there next has the same.
#[test]
fn a_place_is_known_by_all_of_the_path() -> Result<(), Box<dyn std::error::Error>> {
    let font = pert_ui::FontData::from_static;
    let fonts =
        pert_ui::FontSource::fixed(font(pert_ui_noto::SANS), font(pert_ui_noto::SANS_MONO))?;
    let mut ui = pert_ui::Runtime::with_fonts(fonts);
    ui.set_viewport(pert_ui::Viewport::new(200.0, 100.0, 1.0)?)?;
    let chosen = ui.signal(1);
    let mut places = Vec::new();
    for _ in 0..2 {
        let choices = [
            pert_ui::Choice::new(1, "One"),
            pert_ui::Choice::new(2, "Two"),
        ];
        let select = pert_ui::Select::new(&ui, chosen.clone(), choices)?;
        let button = |key: &str| Element::new(key, Button::new("B", |_| Ok(())));
        let long = Element::new("k".repeat(5000), Row::new([button("a"), button("b")]));
        let page = Column::new([long, Element::new("select", select)]);
        let root = ui.mount_tree(Element::new("page", page))?;
        ui.flush(ui.now())?;
        let all = ui.inspect().components;
        assert!(all.iter().any(|record| record.path.is_none()));
        let (told, parts): (Vec<_>, Vec<_>) = all.iter().partition(|record| record.path.is_some());
        let mut different: Vec<_> = all.iter().map(place).collect();
        different.sort_unstable();
        different.dedup();
        assert_eq!(different.len(), told.len() + parts.len());
        places.push(told.into_iter().map(place).collect::<Vec<_>>());
        ui.unmount(&root)?;
    }
    assert_eq!(places[0], places[1]);
    Ok(())
}
