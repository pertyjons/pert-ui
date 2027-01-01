Content is a tree of keyed elements. Flow containers arrange siblings, views
bound regions of the window, and larger structures such as region layouts,
splits, tabs, floating windows and native windows keep each view's identity and
local state while the user rearranges them. The arrangement itself can be saved
as a versioned workspace document.

# Choosing a way

**Children from data.** The first row is the way to start with for fixed
content; the others serve the need their last column names.

| Way | Use it when |
|---|---|
| Containers with fixed children, such as [`Column`] and [`Row`] | the structure does not depend on data |
| [`Each`] | a short list of keyed items described from a binding, with no selection, keyboard navigation or filtering ([children from values](#children-from-values)) |
| [`VirtualList`], [`Table`] or [`Tree`] | a collection the user selects, filters, reorders or edits in place, or one too large to mount whole ([large collections](#large-collections)) |
| [`Dynamic`] | one child whose description depends on a binding's value |
| [`Show`] | a child that exists only while a flag is true: hiding it unmounts it and drops its state |
| [`View::visible_signal`] | content a flag hides and shows, keeping its state and subscriptions while hidden |
| Advanced: [`Runtime::reconcile_children`] | code holding the runtime replaces a parent's children itself |
| Advanced: [`UpdateContext::request_children`] | a custom component describes its own children ([custom widgets](crate::guide::custom_widgets)) |

# Reusing a row

Return a row and let the caller key each copy. Keys distinguish siblings,
so both rows can call their button `add`. Give the rows the same counter
and a separate name signal each. Keep those signals when describing the
rows again so an editor can keep its draft.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::Driver;

fn controls(count: &Signal<u32>, name: &Signal<String>) -> Row {
    let count = count.clone();
    Row::new([
        Button::new("Add", move |_| count.update(|n| *n += 1)).key("add"),
        TextField::new(name).normalize(|s| Ok(s.trim().to_owned())).key("name"),
    ])
}

# let mut ui = Runtime::with_fonts(FontSource::fixed(
#     FontData::from_static(pert_ui_noto::SANS),
#     FontData::from_static(pert_ui_noto::SANS_MONO),
# )?);
# ui.set_viewport(pert_ui::Viewport::new(500.0, 200.0, 1.0)?)?;
let count = ui.signal(0);
let first = ui.signal(String::new());
let second = ui.signal(String::new());
let rows = || [
    controls(&count, &first).key("top"),
    controls(&count, &second).key("bottom"),
];
let page = ui.mount_tree(Column::new(rows()).key("page"))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
for row in ["top", "bottom"] {
    let button = driver.find(&page, &[row, "add"])?;
    driver.click(&button)?;
}
assert_eq!(count.get()?, 2);

let a = driver.find(&page, &["top", "name"])?;
let b = driver.find(&page, &["bottom", "name"])?;
driver.replace_text(&a, "Ada")?;
driver.replace_text(&b, "Grace")?; // leaving the first field saves Ada
assert_eq!(first.get()?, "Ada");
assert_eq!(second.get()?, ""); // normalization keeps a draft until Enter or blur

let [top, bottom] = rows();
ui.reconcile_children(&page, vec![bottom, top])?;
ui.flush(ui.now())?;
assert_eq!(ui.focused(), Some(b.clone()));
assert_eq!(ui.children(&page)?[0], ui.find_descendant(&page, "bottom")?.ok_or("missing bottom row")?);
let mut driver = Driver::new(&mut ui);
assert_eq!(driver.find(&page, &["top", "name"])?, a);
assert_eq!(driver.find(&page, &["bottom", "name"])?, b);
assert_eq!(second.get()?, "");
driver.key(KeyCode::Enter)?;
assert_eq!(second.get()?, "Grace");
assert_eq!(first.get()?, "Ada");
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Mixing fixed and generated children

Use a local vector when assembling children across several branches
before choosing their container. Use stable data keys so inserting a row keeps the
identity of the others. Prefix the data keys to avoid collisions with
fixed keys such as `heading`.

```rust
use pert_ui::{Button, Column, IntoElement, Label};

let editable = true;
let names = [("a", "Ada"), ("b", "Grace")];
let mut children = vec![Label::new("Guests").key("heading")];
if editable {
    children.push(Button::new("Invite", |_| Ok(())).key("invite"));
}
children.extend(names.into_iter().map(|(id, name)| Label::new(name).key(format!("guest-{id}"))));
let guests = Column::new(children).key("guests");
```

When the container is known, write a heading, rows and footer in order
with `Column::new([heading]).extend_children(rows).child(footer)`.
Append before calling [`IntoElement::key`]. Calling [`Element::children`] on
the resulting element replaces the entire list.

Pass an existing iterator chain directly to `new`, for example
`[heading].into_iter().chain(optional).chain(rows)`. An `Option<Element>`
contributes zero or one child. All these forms build the list once.
For changes after mounting use [`Each`] for a keyed list, [`Show`] to mount
and unmount a child, or [`View::visible_signal`] to hide it with its state intact.

# Page margins and alignment

Use [`Container::page`] once around the content of a page or tab. It follows
[`MetricRole::ContentMargin`] when the theme changes. A [`Column`] already
separates a toolbar or row from the next child. Put an editor or table
directly in a tab when it should reach the edges.

```
use pert_ui::{Button, Column, Container, Grid, IntoElement, Label, Runtime, Track};
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let actions = Grid::new([Track::fixed(120.into()), Track::fixed(160.into())], [
    Label::new("Storage").key("title"),
    Button::new("Choose folder", |_| Ok(())).key("choose"),
])?;
let page = Container::page(Column::new([
    actions.key("actions"),
    Label::new("Changes apply immediately.").key("hint"),
]).key("settings"));
ui.mount_tree(page.key("page"))?;
ui.flush(ui.now())?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Buttons, fields and groups already inset their content. A plain
[`Container::new`] stays flush, so wrapping a control to add a background
or clip does not add a second inset. For a custom row of bare content,
[`Container::control`] follows the theme's horizontal and vertical control
padding. Override a single axis only when the layout calls for it.

```
use pert_ui::{Container, Group, IntoElement, Label};

let row = Container::control(Label::new("Reading room").key("title")).key("note");
// The row supplies the side insets. Keep the group's vertical padding.
let panel = Group::new(row).padding_x(0).key("notes");
```

[`Container::padding`] and [`Group::padding`] replace both axes. Later
`padding_x` and `padding_y` calls replace just their own axis. Zero removes
that inset and fixed logical lengths stay fixed across density changes.

[`Grid`] centers shorter children vertically like [`Row`]. To preserve the
previous full-height allocations, set `.align(Align::Stretch)` on the grid.
Use `.align(Align::Start)` to line up the tops of longer descriptions.

# Views, groups and region layouts

[`RegionLayout`] supplies optional full-width top/bottom regions, middle-band left/right
regions, and a filling center. Nest another region layout in any region without creating
a window, event loop or modal scope. Edges size to content; fixed edge extents
remain explicit semantic choices. Each region supplies both-axis overflow access.
Present neighboring regions have dividers, eight logical pixels wide at Standard
density and locked by default. At Standard density top/bottom viewport heights
have a 24-pixel minimum, left/right widths 64 pixels, and center 64 by 64. When these minima cannot fit, the region layout itself scrolls.
Missing regions add no divider. Give an edge a resize permission with `left_resizable`
(or another edge) to enable user resizing: `true`, `false` or a `ReadSignal<bool>`,
as a [`Permission`] takes. `resizable` restricts every edge at once, and the
stricter permission wins; locking during a drag restores the preceding preference.

```rust
use pert_ui::{Button, Element, Group, Label, RegionLayout, Runtime, Viewport};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
ui.mount_tree(Element::new("workspace", RegionLayout::new()
    .top(Element::new("toolbar", Button::new("Save", |_| Ok(()))))
    .left(Element::new("navigation", Label::new("Views")))
    .center(Element::new("editor", RegionLayout::new()
        .top(Element::new("local-tools", Label::new("Editor tools")))
        .center(Element::new("content", Group::titled("Details", Element::new("body", Label::new("Content")))))
    ))
    .bottom(Element::new("status", Label::new("Ready")))
))?;
ui.flush(Duration::ZERO)?;
let _scene = ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

[`View::visible_signal`] controls descendant visibility through a binding, preserving state
and suspending deadlines. [`ScrollArea`] defaults to vertical scrolling and reveals
focused descendants automatically. Wheel/arrows/page keys scroll; Home/End reach
the bounds. Thin indicators use retained foreground drawing above children.
For aligned sibling views, give each [`ScrollArea::vertical_position`] the
same signal from `ui.signal(Length::ZERO)`. Use [`ScrollArea::show_scrollbars`]
with `false` on a row header to leave one draggable thumb on the body. Set it to scroll from code.
Each view keeps its own visible range. [`ScrollArea::horizontal_position`]
works independently. For a custom viewport read [`ScrollbarMetrics`] during
arrangement and use [`ScrollbarGeometry`] for hit testing, dragging and paint.

Custom containers share [`Component::child_visible`], `can_reveal`, `reveal`,
`clips_children` and `paint_foreground`, plus [`ArrangeContext::place_clipped`]
for independent cell boundaries. Flow/view/group components allow overflow
to reach an enclosing scroll viewport; explicit [`Container`] and `ScrollArea` clip.
A component's own drawing still clips to its allocation. Successful arrangement
invalidates that component's drawing cache, including geometry-dependent foreground.
Unchanged branches retain layout/drawing. Focus traversal skips targets that remain
fully clipped after a reveal attempt. No periodic timer powers scrolling.

# Growing, shrinking and stretching rows and columns

[`Element::with_grow`] gives a child of a [`Row`] or [`Column`] a share of the
space the container's allocation leaves over, and [`Align::Stretch`] makes
children fill the cross axis: a column's width, or the height a row is
allocated. A row grown in a column therefore stretches tall controls, such as a
vertical [`Slider`] beside a [`LevelMeter`], over the whole strip. A row's
measured height stays its tallest child's, so it fills what its parent gives
without asking for more; children keep their own maximum and minimum heights.
A custom container does the same with the size its
[`Component::arrange`] receives.

When a row's width or a column's height is bounded and the natural lengths do
not fit, the grown children give up the difference, by weight and down to each
one's minimum. A row measures a child it shrank again at its final width, so
wrapped text makes the row taller and an ellipsis label truncates. Children
without a weight keep their length, so a row of fixed content still overflows,
which development validation reports. [A progress column](#a-progress-column)
puts a bar beside its percentage in a narrow table cell.

```rust
use pert_ui::{parameter::*, prelude::*};
use pert_ui::testing::*;
use pert_ui::Orientation;
use std::time::Duration;
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(200.0, 400.0, 1.0)?)?;
let (gain, _host) = ui.parameter(
    ParameterId::new(1, 1, "gain")?,
    ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?,
)?;
let strip = ui.mount_tree(Element::new("strip", Column::new([
    Element::new("name", Label::new("Channel 1")),
    Element::new("controls", Row::new([
        Element::new("gain", Slider::new(gain).orientation(Orientation::Vertical)),
    ]).align(Align::Stretch)).with_grow(1),
])))?;
ui.flush(Duration::ZERO)?;
let fader = ui.find_descendant(&strip, "gain")?.ok_or("mounted")?;
let row = ui.find_descendant(&strip, "controls")?.ok_or("mounted")?;
assert_eq!(ui.bounds(&fader)?.map(|b| b.height()), ui.bounds(&row)?.map(|b| b.height()));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A [`Grid`] does not grow children. [`Grid::new`] sizes each column by its own
[`Track`]. [`Grid::equal`] gives every column one width with a minimum, so the
sections of a card line up. A child there can take several columns with
[`Element::with_column_span`].

# Independent split dividers

Split panes and their sizing/axis types are in [`crate::windowing`], beside
the prelude rather than inside it. Import that module when adding a split
to an application: `use pert_ui::{prelude::*, windowing::*};`.

[`SplitPane`] defaults to equal shares and enabled resizing. `LeftRight`/`TopBottom`
name child placement. Choose a ratio or a fixed first/second extent only when that
has meaning for the workspace. Locking is independent of sizing, so locked ratios
still follow window proportions and locked extents retain their preferred size.

```rust
use pert_ui::{Container, Element, Length, Runtime, SplitAxis, SplitPane, SplitSizing, Viewport};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
let resize_enabled = ui.signal(true);
ui.mount_tree(Element::new("editor-log", SplitPane::new(SplitAxis::TopBottom,
    Element::new("editors", SplitPane::new(SplitAxis::LeftRight,
        Element::new("main", Container::default()),
        Element::new("details", Container::default()),
    ).sizing(SplitSizing::first(Length::from(240))).locked()),
    Element::new("log", Container::default()),
).sizing(SplitSizing::second(Length::from(100))).resizable(resize_enabled.read_only())))?;
ui.flush(Duration::ZERO)?;
resize_enabled.set(false)?; // cancels a tentative drag, retaining all children
ui.flush(Duration::ZERO)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Drag the divider or focus it and use its axis arrows (8 pixels; Shift: 1; PageUp and PageDown: 32).
Release commits; Escape, context loss, locking or losing a child cancels and restores
the original preference. One input source owns a resize at a time: arrow resizing
is ignored during a pointer drag, and pointer resize admission is ignored while
resize keys remain held. Arrows from focused child controls never resize an ancestor.

Hard minimums/maxima propagate through nested splits using the public, cached
[`Component::measure_limits`] contract. Infeasible minima remain scrollable inside
[`ScrollArea`]/[`RegionLayout`]; both maxima leave trailing spare space. Temporary clamping
never rewrites the preference. Unrepresentable aggregate minimums return a layout
error; upper bounds saturate at the largest representable logical extent.
Committed divider positions are part of the workspace document (see
[below](#workspaces)); undo of layout changes stays with the host.

Custom containers receive owned immediate [`ChildInfo`] snapshots in [`UpdateContext`];
structural changes schedule an owner update. [`Component::cancel_input`] allows a
custom interaction to restore layout state and invalidate it; its default calls
`input_reset` and invalidates paint, and an override must release held-key
actions itself, since the runtime does not call `input_reset` separately.

# Retained tabs and resizable edges

[`Tabs`] selects the first keyed [`Tab`] by default. Inactive content retains state
and suspends presentation deadlines. The themed title strip (minimum 36 logical pixels at Standard) scrolls overflowing
titles with arrows or the wheel; selected content has automatic overflow access.
Left/Right/Home/End navigate focused tabs; Ctrl+Tab also works from their content.
There are no close buttons by default. [`Tabs::reorderable`] lets the user move
titles by dragging or with Alt+arrows, and asks the application to accept each move. Selection survives reorder; removal chooses
the following neighbor, or the last remaining tab. Titles are display metadata,
independent of identity, and can change during keyed reconciliation.

```rust
use pert_ui::{Button, Element, Label, Runtime, RegionLayout, Tab, Tabs, Viewport};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
let resize = ui.signal(true);
ui.mount_tree(Element::new("workspace", RegionLayout::new()
    .left(Element::new("navigation", Label::new("Navigation")))
    .left_resizable(resize.read_only())
    .center(Element::new("views", Tabs::new([
        Tab::new("editor", "Editor", Element::new("action", Button::new("Apply", |_| Ok(())))),
        Tab::new("overview", "Overview", Element::new("summary", Label::new("Overview content"))),
    ])))
))?;
ui.flush(Duration::ZERO)?;
resize.set(false)?;
ui.flush(Duration::ZERO)?;
let _scene = ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Adding and closing retained tabs

The application owns its open records and each record's text binding. A
`Dynamic` description turns those records into tabs with stable keys; keeping
a key and component type retains the editor's identity and local state.
Adding, selecting and removing a record are separate operations. Queue runtime
navigation from an input callback with `EventContext::defer`:
`Runtime::reveal_child` flushes pending descriptions before looking up the tab
key, so the write and selection can share that deferred operation.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

#[derive(Clone)]
struct Note { key: String, text: Signal<String> }
impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.text.read_only().same_source(&other.text.read_only())
    }
}
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(600.0, 300.0, 1.0)?)?;
let notes = ui.signal(vec![Note { key: "first".to_owned(), text: ui.signal("Kept".to_owned()) }]);
let root = ui.mount_tree(Dynamic::new(&notes, |_, notes| {
    Tabs::new(notes.iter().map(|note| Tab::new(
        note.key.clone(), note.key.clone(), TextArea::new(&note.text).key("editor"),
    ))).key("tabs")
}).key("notes"))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let tabs = driver.find(&root, &["tabs"])?;
let first = driver.find(&tabs, &["first", "editor"])?;
let next = Note { key: "second".to_owned(), text: driver.runtime().signal("New".to_owned()) };
let records = notes.clone();
let target = tabs.clone();
let _request = driver.runtime().defer(move |ui| {
    records.update(|notes| notes.push(next))?;
    // The pending Dynamic description is observed before this key lookup.
    ui.reveal_child(&target, "second")?;
    Ok(())
})?;
driver.settle()?;
assert_eq!(driver.find(&tabs, &["first", "editor"])?, first);
assert!(driver.semantics(&tabs)?.items[1].selected);
// After any application save/discard decision, remove the record by stable key.
notes.update(|notes| notes.retain(|note| note.key != "second"))?;
driver.settle()?;
assert_eq!(driver.find(&tabs, &["first", "editor"])?, first);
assert!(driver.semantics(&tabs)?.items[0].selected);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A tab key identifies an open record, not its caption or display index. Keep
canonical text and the last saved text in application state, derive its modified
title from those bindings, and apply the save/discard policy before removing
the record. The library retains editors while their keys survive and owns no
application document or save policy.

# Focus after closing the selected tab

Removing the selected tab selects its neighbour, and [`Tabs::on_select`]
reports that with [`ChangeOrigin::Redescription`]. Focus that was in the
removed editor falls back to the strip, so typing reaches no editor until the
user moves focus. An application that wants typing to continue in the new
tab's editor refocuses it itself, without taking focus from another region:

- `on_select` writes each reported selection to an application signal, its
  record of the selected key, and acts only on a `Redescription` change while
  the strip itself has focus ([`EventContext::focused`]). That includes a
  strip the user had focused before the removal: the rule does not tell it
  apart from focus that fell back from the removed editor.
- It queues the refocus with [`EventContext::defer`], holding the strip's ID
  and the newly selected key.
- The queued work runs at the start of the next flush, before that flush
  reports a selection that input made meanwhile, such as an arrow key on the
  strip. It flushes first, so such a change reaches the record. Then it does
  nothing unless the strip still has focus ([`Runtime::focused`]) and the
  queued key is still the selected one: focus the user moved elsewhere, and a
  tab chosen since, stay as they are.
- It looks the editor up below the strip with [`Runtime::find_descendant`],
  under a key unique in the application, since that lookup refuses an
  ambiguous key, and leaves focus on the strip when the tab has no editor.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

#[derive(Clone)]
struct Note { key: String, text: Signal<String> }
impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.text.read_only().same_source(&other.text.read_only())
    }
}
fn editor_key(note: &str) -> String { format!("note-editor-{note}") }

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(600.0, 300.0, 1.0)?)?;
let note = |key: &str| Note { key: key.into(), text: ui.signal(format!("Text of {key}")) };
let notes = ui.signal(vec![note("first"), note("second"), note("third")]);
// The strip starts on its first tab, which `on_select` does not report.
let selected = ui.signal(Some("first".to_owned()));
let record = selected.clone();
let root = ui.mount_tree(Column::new([
    TextField::new(ui.signal(String::new())).key("search"),
    Dynamic::new(&notes, move |_, notes| {
        let selected = record.clone();
        Tabs::new(notes.iter().map(|note| Tab::new(
            note.key.clone(), note.key.clone(),
            TextArea::new(&note.text).key(editor_key(&note.key)),
        )))
        .on_select(move |cx, change| {
            selected.set(change.selected.clone())?;
            if change.origin == ChangeOrigin::Redescription
                && cx.focused()
                && let Some(key) = change.selected.clone()
            {
                let (tabs, selected) = (cx.id(), selected.clone());
                cx.defer(move |ui| {
                    ui.flush(ui.now())?; // selections made since reach `selected`
                    let current = selected.get()?;
                    if ui.focused().as_ref() != Some(&tabs) || current.as_deref() != Some(&key) {
                        return Ok(());
                    }
                    match ui.find_descendant(&tabs, &editor_key(&key))? {
                        Some(editor) => ui.focus(&editor),
                        None => Ok(()),
                    }
                })?;
            }
            Ok(())
        })
        .key("tabs")
    }).key("notes").with_grow(1),
]).key("app"))?;

let mut driver = Driver::new(&mut ui);
driver.settle()?;
let tabs = driver.find(&root, &["notes", "tabs"])?;
let editor = |ui: &Runtime, note| ui.find_descendant(&tabs, &editor_key(note));
let first = editor(driver.runtime(), "first")?.ok_or("an editor")?;
driver.runtime_mut().focus(&first)?;
// Close the focused editor's tab. The flush that removes it reports the new
// selection, and the next one runs the queued refocus.
notes.update(|notes| notes.retain(|note| note.key != "first"))?;
driver.settle()?;
driver.settle()?;
let second = editor(driver.runtime(), "second")?.ok_or("an editor")?;
assert_eq!(driver.runtime().focused(), Some(second));
driver.type_text("Edited. ")?;
assert_eq!(notes.get()?[0].text.get()?, "Edited. Text of second");

// Focus in another region stays there.
let search = driver.find(&root, &["search"])?;
driver.runtime_mut().focus(&search)?;
notes.update(|notes| notes.retain(|note| note.key != "second"))?;
driver.settle()?;
driver.settle()?;
assert_eq!(selected.get()?.as_deref(), Some("third"));
assert_eq!(driver.runtime().focused(), Some(search));
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Native windows

`Tabs::detachable(true)` lets a title be dragged out of its strip and released to
open its retained view in an independent native window. A detachable strip reserves
an `OpenInNew` marker slot in every title, so the affordance appears without
reflowing the strip: hovering a docked title shows the marker in Muted and uses the
Move cursor, while a title being dragged out, and one whose view is already
detached, become emptied SurfaceContainer slots with a PanelBorder outline, a Muted
title and the marker in Primary. The marker is presentation only; the whole title
stays the hit area, and pressing a detached title activates its window instead of
duplicating content.

Tabs are not the only detachable unit. [`EventContext::detach_view`] and
[`Runtime::request_detach`] move any mounted view, so an application can offer a
button, a command or its own gesture for a panel that is not a tab. The view keeps
its incarnation, local state, bindings and scheduling; closing the window re-docks
it under the default [`DetachedClosePolicy`].

A detached panel of [`ToolWindowLayout`] can close or return to docking while
another tab is selected or the original window is hidden. An unrequested close
returns the panel collapsed, while a controller dock or collapse applies its
requested state and keeps its retained content. This leaves the active tab and
focus alone. Other containers require a visible destination unless they opt in
through [`Component::accepts_hidden_redock`].

Detachment is permitted per item, and nothing is detachable by accident: a strip
offers the gesture only after `Tabs::detachable(true)`, and `Tab::detachable(false)`
excludes one title from a strip that does. Both are [`Element::with_detachable`],
which any view can set. A refusal is enforced centrally, so a host's `prepare_detach`,
`request_detach` and `detach_view` all return [`RuntimeError::NotDetachable`] instead
of moving the view, and [`Tabs`] offers that title no marker, no Move cursor and no
drag-out. Reconciliation updates the permission without remounting; an already
detached view keeps its window and can still re-dock. Containers read the same
metadata through [`ChildInfo::detachable`].

With the `desktop` feature, [`App`] opens and closes the native windows these
requests describe; a custom host takes them with
[`HostIntegration::take_presentation_requests`](crate::host::HostIntegration::take_presentation_requests)
and completes each one. A detached tab or
tool window whose title changes asks for its open window to be retitled with
`PresentationAction::Retitle` ([`EventContext::set_window_title`]); a custom host
sets the native title and completes the request. Native multi-window support is
experimental; see [`NativeWindowOptions`] and `DetachedClosePolicy`.

# Content-sized splits and custom selection containers

[`SplitSizing::CONTENT_FIRST`] and `CONTENT_SECOND` follow child content until a
resize commits a fixed extent. Cancellation restores the content rule. RegionLayout
edges reuse this behavior and the same constrained split implementation.
Custom selection containers can use labeled [`Element`] descriptions,
[`UpdateContext::children`] snapshots and [`EventContext::request_focus`]; the latter
applies after updates/layout and ignores hidden, removed or nonfocusable targets.

# Fixed chrome with independent scrolling

A fixed frame starts at its allocation origin, preserving its menu and tab strip.
Tabs own the scrollable content beneath their strip. Fixed overflow clips below
hard minima; enlarge the allocation to recover clipped controls. `View::fixed()`
provides the same local clipping boundary for an individual view and
[`ScrollAxes::None`] selects it on a viewport. These do not escape scrolling ancestors.

```rust
use pert_ui::{Runtime, Viewport, RegionLayout, Element, Button, Tabs, Tab, Label};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
ui.mount_tree(Element::new("app", RegionLayout::new().fixed()
    .top(Element::new("menu", Button::new("Save", |_| Ok(()))))
    .center(Element::new("tabs", Tabs::new([
        Tab::new("first", "First", Element::new("content", Label::new("Long content"))),
        Tab::new("second", "Second", Element::new("content", Label::new("Other content"))),
    ])))))?;
ui.flush(Duration::ZERO)?;
ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Floating windows inside a view

Windows overlap inside a [`WindowLayer`]. Decorations, close, movement and corner
resizing are defaults; minimization is optional. Sizes include the title bar and
frame, in logical pixels. Every content value is an ordinary [`Element`]. Focus a
frame and use Alt+arrows to move or Alt+Shift+arrows to resize it. Pointer drags
commit on release; Escape, focus loss or hiding cancels the tentative change.

```rust
use pert_ui::{Element, FloatingWindow, Label, Point, Runtime, Size, Tabs, Tab,
              TextField, View, Viewport, WindowLayer, WindowStatus};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
let editor = FloatingWindow::new(&ui, "editor", "Properties",
    Element::new("tabs", Tabs::new([
        Tab::new("general", "General", Element::new("name",
            TextField::new(ui.signal("Untitled".to_owned())))),
        Tab::new("details", "Details", Element::new("label", Label::new("Details"))),
    ])))
    .initial_size(Size::from([400, 280]))?
    .position(Point::new(40.0, 30.0)?)?
    .minimizable(true);
let controller = editor.controller();
let root = ui.mount_tree(Element::new("view", View::new(Element::new("windows",
    WindowLayer::new([editor])))))?;
ui.flush(Duration::ZERO)?;
let _drawing = ui.paint()?;
controller.minimize()?;
ui.flush(Duration::ZERO)?;
assert_eq!(controller.status().get()?, WindowStatus::Minimized);
assert!(ui.next_deadline().is_none());
controller.restore()?;
ui.flush(Duration::ZERO)?;
ui.unmount(&root)?;
assert_eq!(controller.status().get()?, WindowStatus::Closed);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A fixed palette can supply a custom drag bar without standard decorations. Titles
use Button padding and vertical centering. Standard title icons have no resting
background; use [`Button::frameless`] or [`Menu::icon`] for matching custom actions.

```rust
use pert_ui::{Button, Element, FloatingWindow, Icon, Label, Point, Runtime, Size,
              Tooltip, WindowLayer, Viewport};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(700.0, 500.0, 1.0)?)?;
let palette = FloatingWindow::new(&ui, "palette", "Tools",
    Element::new("save", Button::icon(Icon::Save, "Save", |_| Ok(()))))
    .decorated(false)
    .drag_area(Element::new("handle", Label::new("Drag tools")))
    .fixed_size(Size::from([240, 100]))?;
let inspector = FloatingWindow::new(&ui, "inspector", "Inspector",
    Element::new("content", Label::new("Ordinary window content")))
    .position(Point::new(160.0, 80.0)?)?
    .title_action(Element::new("info", Tooltip::new(
        Element::new("button", Button::icon(Icon::Info, "Information", |_| Ok(())).frameless()),
        "Information")));
ui.mount_tree(Element::new("layer", WindowLayer::new([palette, inspector])))?;
ui.flush(Duration::ZERO)?;
let _drawing = ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Applications own save/confirmation decisions. `on_close` can defer acceptance;
[`WindowController::close`] later accepts closure without repeating that callback. Closing
removes the subtree at a safe flush (hidden owners process it when next visible).
Closing is terminal: use a new description and keyed reconciliation to reopen.

```rust
use pert_ui::{Element, FloatingWindow, Label, Runtime, Viewport, WindowCloseAction,
              WindowLayer, WindowStatus};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(700.0, 500.0, 1.0)?)?;
let confirmation_requested = ui.signal(false);
let requested = confirmation_requested.clone();
let window = FloatingWindow::new(&ui, "document", "Document",
    Element::new("body", Label::new("Unsaved content")))
    .on_close(move |_| {
        requested.set(true)?;
        Ok(WindowCloseAction::KeepOpen)
    });
let controller = window.controller();
let layer = ui.mount_tree(Element::new("windows", WindowLayer::new([window])))?;
ui.flush(Duration::ZERO)?;
// After the application's confirmation/save operation succeeds:
controller.close()?;
ui.flush(Duration::ZERO)?;
assert_eq!(controller.status().get()?, WindowStatus::Closed);
assert!(ui.children(&layer)?.is_empty());
# Ok::<(), Box<dyn std::error::Error>>(())
```

Stacked custom containers use [`Component::stacks_children`],
[`Component::child_stacking_priority`], [`Component::layout_position`], and
[`MeasureContext::position`]. Priorities keep background content below floating
children; focus raises children within equal priorities. Request layout when
stacking or priorities change to refresh stationary hover and drag targets.
That refresh is a repeated pointer move ([`PointerEvent::is_refresh`]): a
custom container that moves children during a drag invalidates only when the
drag's derived offset changes, as [`Component::pointer_input`] shows, or its
own layout keeps producing the next move.
They share ordinary
[`Painter`], clipping, input, identity, and lifecycle contracts.

Children that overlap on purpose must say so, or development validation reports
[`ValidationCode::UnexpectedOverlap`]. A stacking parent permits overlap among
its children, and a press or focus then raises the child within its priority. For
content whose order is fixed by the application, such as shapes on a canvas in
document order, either return that order from
[`Component::child_stacking_priority`] or leave stacking off and report
[`OverlapPolicy::Allow`] in each overlapping child's
[`ComponentDetails::validation`] from [`Component::inspect`]. Floating windows
introduce no native window, event loop, worker endpoint, or GPU dependency.

# Tool windows

A [`ToolWindowLayout`] puts tools around the main content, as an IDE does. Each
[`ToolWindow`] has a button on a stripe along its edge; the button expands it as
a panel at that edge and collapses it again. An edge holds a stripe as soon as a
tool window is described on it, and each stripe has a start and an end group
with at most one expanded tool window each. A collapsed tool window keeps its
state, as an unselected tab does.

The user resizes a panel by its divider and rearranges it from the options menu
in its header or the context menu of its stripe button. The application does
the same through a [`ToolWindowController`], which is how a command such as
Alt+1 opens a tool: the layout binds no shortcuts of its own.
[`ToolWindowLayout::on_change`] reports every change with its origin.

```rust
use pert_ui::{ChangeOrigin, Element, Icon, KeyAction, KeyCode, Label, Length, Runtime,
              ToolEdge, ToolWindow, ToolWindowController, ToolWindowLayout, Viewport};
use std::{cell::RefCell, rc::Rc, time::Duration};
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(900.0, 600.0, 1.0)?)?;
let workspace = || {
    ToolWindowLayout::new(Element::new("editor", Label::new("Document")))
        .center_min_width(Length::from(240))
        .bottom_stripe_content(Element::new("status", Label::new("Ready")))
        .window(ToolWindow::new("files", "Files", Element::new("tree", Label::new("Files")))
            .icon(Icon::Folder)
            .extent(Length::from(220))
            .expanded(true))
        .window(ToolWindow::new("log", "Log", Element::new("lines", Label::new("Log")))
            .icon(Icon::Info)
            .edge(ToolEdge::Bottom))
};

// Stripes on two edges, a reactive expansion binding, and a command that opens a tool.
let tools = ToolWindowController::new();
let log_open = tools.expanded_binding(&ui, "log")?;
let changes = Rc::new(RefCell::new(Vec::new()));
let seen = changes.clone();
let layout = workspace().controller(&tools).on_change(move |_, change| {
    seen.borrow_mut().push((change.key.clone(), change.expanded, change.origin));
    Ok(())
});
let root = ui.mount_tree(Element::new("frame", layout))?;
ui.flush(Duration::ZERO)?;
assert!(!log_open.get()?);
tools.expand("log")?;
assert!(tools.is_expanded("log")?, "a change shows in the next query");
ui.flush(Duration::ZERO)?;
assert!(log_open.get()?);
assert_eq!(*changes.borrow(), [("log".to_owned(), true, ChangeOrigin::Application)]);
ui.unmount(&root)?;

// A locked layout is fixed for the user and still open to the application.
let fixed = ToolWindowController::new();
let root = ui.mount_tree(Element::new("frame", workspace().locked().controller(&fixed)))?;
ui.flush(Duration::ZERO)?;
let stripe = ui.find_descendant(&root, "stripe-bottom")?.ok_or("no bottom stripe")?;
ui.focus(&stripe)?;
ui.key_input(KeyCode::Enter, KeyAction::Press)?;
ui.key_input(KeyCode::Enter, KeyAction::Release)?;
ui.flush(Duration::ZERO)?;
assert!(!fixed.is_expanded("log")?, "the stripe does not toggle");
fixed.expand("log")?;
ui.flush(Duration::ZERO)?;
assert!(fixed.is_expanded("log")?);
# Ok::<(), Box<dyn std::error::Error>>(())
```

**Edges.** [`ToolWindowLayout::edge`] sets what an edge holds when the default
is not wanted: [`EdgeMode::Panels`] gives it panels without a stripe, for tools
only the application opens, and [`EdgeMode::None`] keeps it empty.
[`ToolWindow::group`] puts a tool window in its stripe's end group, and when
both groups of an edge are expanded a divider between the two panels moves the
split (starting from [`ToolWindowLayout::group_split`], or equal when
undescribed). [`ToolWindowLayout::top_stripe_content`] and
[`ToolWindowLayout::bottom_stripe_content`] place an application element (such
as a status readout) in the gap between a horizontal stripe's start and end
groups without adding another row.

**Overlay, floating and own window.** [`ToolWindow::overlay`] makes a tool
window slide over the main content instead of taking room from it; it hides
when focus leaves it. [`ToolWindowMode::Floating`] shows the panel as a frame
over the layout that the user moves and resizes, and [`ToolWindowMode::Window`]
opens it in a native window of its own when it is expanded. The panel is the
same component in every mode, so its content keeps its state. The user switches
between them in the options menu; the application describes a start with
[`ToolWindow::mode`] and changes it with [`ToolWindowController::set_mode`].

**Maximizing.** [`ToolWindow::maximizable`]`(true)` adds a button to the panel's
header that lets it fill the layout for a while, for a log or a plot that is
cramped at its edge, and then returns it to where it was. The rest of the layout
is hidden meanwhile: it keeps its state but does no work, so a live trace in the
center starts over when it shows again. A menu bar, dialogs and toasts that
should stay belong around the layout, not in its center. The application
maximizes and restores with [`ToolWindowController::set_maximized`].

**Permissions.** Each thing the user may do has a builder that takes a
[`Permission`]: toggling, resizing, moving, reordering, dragging stripe
buttons, overlaying, floating and detaching, on the layout for every tool
window and on a [`ToolWindow`] for one; the stricter of the two applies.
Maximizing is the exception: it is off until a [`ToolWindow`] turns it on.
[`ToolWindowLayout::locked`] denies them all. A permission bound to a signal
follows it, and revoking one during a held resize or move cancels the gesture.
Permissions never restrict the controller, a reveal or a workspace restore.

**Geometry.** [`ToolWindow::extent`] describes a panel's starting size; without
it a panel takes a quarter of the post-stripe axis length.
[`ToolWindowLayout::center_min_width`] and [`ToolWindowLayout::center_min_height`]
reserve space for nested center content (alongside the center child's hard
minimum) while keeping panel preferences intact across temporary viewport
shrinks. The controller reads and sets a panel's extent, a floating frame and
an edge's split, and each has a reset that returns to the described or default
value. [`ToolWindowController::expanded_binding`] exposes a tool window's
expanded state as a read-only binding that stays in sync across mount,
workspace restore and user interaction.

**Workspace.** A layout takes part in [workspace](#workspaces) capture and
restore with everything the user arranged: which tool windows are expanded,
their edges, groups, order and modes, and the sizes, frames and splits that
were chosen. Tool window keys are the identity, so keep them stable.
`persist(false)` leaves a layout out.

**Names and help.** Stripe buttons show icons, or icons and names with
[`ToolWindowLayout::show_names`] or a signal given to
[`ToolWindowLayout::bind_show_names`]. A button that shows no name is named by
its help on hover and keyboard focus. The type's reference documentation holds
the full contract, including keyboard handling and the workspace fields.

# Workspaces

[`Runtime::capture_workspace`] records the arrangement the user made, keyed by
element key paths: split and region divider positions, scroll positions, the
selected tab, floating window placement, table columns and zoom views, plus the
application zoom. [`Workspace::encode`] produces a separately versioned text
document, [`Workspace::decode`] validates one, and [`Runtime::restore_workspace`]
applies it and reports what it applied, deferred, ignored or rejected in a
[`WorkspaceReport`]. The document holds no application data, focus, active
gestures or detached native windows. Custom components take part through
[`Component::workspace_state`], which returns an error rather than `None`
when it cannot build its state: the capture then fails as a whole with
[`WorkspaceError::Participant`], naming that component's path, instead of
silently leaving it out. [Getting started](crate::guide::getting_started)
has a complete capture and restore.

Collapsible sections and accordions remember their expansion in the
workspace by default, a property grid its resized label column and a tool
window layout which tool windows are open and their sizes; `persist(false)`
opts out. Table restoration follows the current column capabilities, and an
incompatible saved column order rejects that table's entry without applying
its widths or order.

# Children from values

[`Dynamic`], [`Show`] and [`Each`] describe children from a binding, so a view
whose structure depends on data needs no custom component. Each describes its
children again only when the value changes; children that keep their key keep
their state and focus. [`Show`] unmounts its child while the flag reads false,
whereas [`View::visible_signal`] hides content and keeps it.

```rust
use std::time::Duration;
use pert_ui::prelude::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let tasks = ui.signal(vec!["Write the plan".to_owned()]);
let details = ui.signal(false);
let (add, toggle) = (tasks.clone(), details.clone());
let view = Column::new([
    Each::new(&tasks, Clone::clone, |_, task| Label::new(task.as_str())).key("tasks"),
    Show::new(&details, |_| Label::new("Details are shown").key("text")).key("details"),
    // A task's text is its key here, so each new task gets distinct text.
    Button::new("Add", move |_| {
        add.update(|tasks| tasks.push(format!("Task {}", tasks.len() + 1)))
    })
    .key("add"),
    Button::new("Details", move |_| toggle.toggle()).key("toggle"),
]);
let root = ui.mount_tree(view.key("content"))?;
ui.flush(Duration::ZERO)?;
tasks.update(|tasks| tasks.push("Ship it".to_owned()))?;
ui.flush(Duration::ZERO)?;
assert!(ui.find(&root, &["tasks", "Ship it"])?.is_some());
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Each` describes every item and offers no selection, keyboard navigation or
filtering. For a list the user selects, filters, reorders or edits in place,
use a [`VirtualList`], as [an editable list of
records](#an-editable-list-of-records) shows.

# Large collections

[`VirtualList`] mounts only the items near its viewport, from a [`ListSource`]
whose [`ListItems`] answer the count, the key at a position and the element at a
position; keys, not positions, identify rows, so a row keeps its state and focus
across a change of the source. The list keys each element it builds with the
key at its position. It lays out one or more lanes, horizontally or
vertically, with fixed or estimated extents. [`Table`] adds columns that can be
resized, sorted and moved, with its state in a [`TableController`]: a header
press or Alt+Up/Down on the active cell asks the application to sort, and the
controller fixes widths from code as a drag does. [`Tree`] shows a
[`TreeSource`] of nested rows whose expansion lives in a [`TreeController`]. All three
share [`ListSelection`] for single or multiple selection, and lists and trees can
be made reorderable by dragging.

For a vector, array or shared slice, [`DataSource::new`] creates a
snapshot on the UI thread. [`DataSource::from_owner`] takes a function
that borrows a slice from a larger document, so sharing an `Rc` keeps the
records in one place. A clone shares the view. Publish a new snapshot when
records change. The view and its callbacks must stay consistent until the
last source using it is dropped.

[`DataSource::list_rows`] and [`DataSource::table_rows`] return a
[`ListSource`] and a [`TableSource`] directly. Supply stable unique keys and
a row or cell builder. [`DataSource::search_text`] provides search text for
lists, grids and trees. Tables use [`DataSource::cell_text`] to join the
searchable cells in column order. Both providers are optional. Key lookup
scans the view. For indexed or generated rows, implement [`ListItems`] or
[`TableItems`] and wrap the result with [`ListSource::new`] or
[`TableSource::new`]. A list observes a binding of its source, such as a
signal or [`ListFilter::items`].

A collection mounts the rows inside the height it is allocated, so it needs a
bounded one. A window or detached view, a [`SplitPane`] pane, a [`Container`] or
[`CollectionFilter`] with a bounded allocation, a [`Tab::fixed`] tab, a
[`RegionLayout::fixed`] region, a [`View::fixed`] view and a grown child of a
bounded [`Column`] give one: a grown child of a column shrinks to what the
other children leave, so a toolbar above a grown collection works. Default
[`Tab::new`] and [`RegionLayout`] content and a [`ScrollArea`] do not, since
they scroll content at its natural size, which for a collection is its whole
content; in debug builds validation reports such a collection as
[`ValidationCode::UnboundedCollection`]. A bounded [`Row`] offers its height
to every child, so it bounds a vertical collection beside other children, and
a grown horizontal collection gives up the width its siblings need, so a
bounded row bounds a grown horizontal one too.

## Sharing an order across views

[`DataSource::sorted_by`] reorders positions and shares the records.
For an owned vector use [`SortDirection::sorted_by`] to collect sorted
values, or `rows.sort_by(|a, b| direction.apply(a.cmp(b)))` to sort in place.
A list and a grid both follow their source order. The grid sets
[`VirtualList::lanes`]. Choice controls follow the order of the supplied
choices. Keep the keys and values stable as the order changes.

```rust
use pert_ui::prelude::*;
let ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let data = ui.signal(DataSource::new([(7, "Oak"), (2, "Ash"), (9, "Elm")]));
let direction = ui.signal(SortDirection::Ascending);
let ordered = ReadSignal::combine((&data, &direction), |(rows, direction)| {
    rows.sorted_by(*direction, |a, b| a.1.cmp(b.1))
})?;
let choices = ordered.map(|rows| rows.choices(|row| row.0, |row| row.1))?;
let selected = ui.signal(7);
let dropdown = Select::bound(&ui, selected.clone(), choices.clone());
let multiple = MultiSelect::bound(&ui, ui.signal(vec![2]), choices);
let source = ordered.map(|rows| {
    rows.list_rows(|row| row.0.to_string(), |row| Label::new(row.1))
})?;
let list = VirtualList::new(source.clone(), 28.)?;
let grid = VirtualList::new(source.clone(), 28.)?.lanes(2)?;
assert_eq!(source.get()?.key(0).as_deref(), Some("2"));
direction.set(SortDirection::Descending)?;
assert_eq!(source.get()?.key(0).as_deref(), Some("7"));
assert_eq!(selected.get()?, 7);
# let _ = (dropdown, multiple, list, grid);
# Ok::<(), Box<dyn std::error::Error>>(())
```

For grouped choices, sort within each group before flattening it. For
a tree, sort siblings under each parent. Parameter-backed choices keep
the order in the parameter specification. Large data sets can use
[`SortDirection::apply`] on an index without collecting all records.
A table's [`TableSort::apply`] delegates to that same comparison.

## Filtering, grouping and lookup

Start each query from the original snapshot. [`DataSource::filtered`] takes
a predicate, and [`DataSource::matching`] searches the configured text
with a [`FilterMatcher`]. [`DataSource::grouped_by`] preserves the order
in which groups first occur. Build a fresh [`DataSource::index_by`] for
repeated key lookups in a particular view. Positions belong to that view.

```rust
use pert_ui::prelude::*;
let rows = DataSource::new([(7, "Oak", "North"), (2, "Ash", "West"), (9, "Elm", "North")])
    .search_text(|row| row.1.to_owned());
let found = rows.matching("A", &FilterMatcher::substring());
let index = found.index_by(|row| row.0.to_string())?;
let ash = index.get("2").and_then(|&position| found.get(position));
assert_eq!(ash.map(|row| row.1), Some("Ash"));
let groups = rows.grouped_by(|row| row.2);
assert_eq!(groups[0].1.len(), 2);
let picks = found.pick_items(|row| row.0.to_string(), |row| row.1);
assert_eq!(picks[0].key, "7");
let fields = found.properties(
    |row| row.0.to_string(), |row| row.1, |row| Label::new(row.2).key("region"),
);
let grid = PropertyGrid::new(fields);
# let _ = grid;
# Ok::<(), Box<dyn std::error::Error>>(())
```

[`DataSource::tree_rows`] indexes a complete hierarchy and rejects missing
parents and cycles. Use [`TreeController::filter`] to retain ancestors of
matching nodes. Keep [`TreeItems`] for trees that load children on demand.

# Large data

Virtualization bounds the components; the application's data and the
collection's bookkeeping still cost in proportion to the rows they touch:

- Replacing a source ([`TableController::set_source`], a new [`ListSource`] in
  the binding, [`TreeController::set_source`]) rebuilds the descriptions of the
  mounted rows, and an active filter reads every row's text again. A tree
  source's replacement also flattens its expanded branches again, asking
  each expanded node for its children. Coalesce
  appended data into batches, keep one source per view, and do not replace a
  source from a selection callback that changed nothing it shows.
- [`ListItems::index_of`] and [`TableItems::index_of`] default to a scan of
  every row, and reveal, anchoring and the active row call them; keep a
  reverse index from key to position in a large source.
- A filter joins each row's [`TableItems::text`] cells into one string per row;
  offer the text a user searches for, and nothing more.
- [`TreeItems::children`] returns every child key, and expanding a node indexes
  all of them; very wide nodes cost in proportion to their children.
- A table builds every column of each mounted row, also the columns scrolled
  out of view.

The [log explorer example](https://github.com/pertyjons/pert-ui/blob/main/examples/log-explorer/src/main.rs)
puts this together over a generated log of hundreds of thousands of lines:
bounded tables and a tree, row identities with a reverse index, loading in
batches on a worker, appended lines inserted into each table's order instead
of rebuilding it, a live tail that follows the last shown row, an Errors view
that detaches, copying per table and selectable detail text. Its headless
session reports mounted counts and flush times and checks that the counts
stay bounded: `cargo run -p pert-ui-example-log-explorer -- --headless`. Leave
`-- --headless` out to open its window.

# An editable list of records

The application keeps its records in its own value, here a
`Signal<Vec<Task>>`, and the list shows them through [`DataSource`]
over a copy of that value. Each piece then has one job:

- **Source.** [`ReadSignal::map`] wraps the records in a new [`ListSource`]
  whenever they change, keyed by each record's identity, never its position,
  and offering its title as [`ListItems::text`] for the filter.
- **Filter.** A [`ListFilter`] over that source, shown by a
  [`CollectionFilter`] field, publishes the rows that match in
  [`ListFilter::items`], which the list binds instead of the source.
- **Selection and actions.** A [`ListSelection`] makes the list a Tab stop
  that the arrows navigate; [`VirtualList::on_activate`] runs on Enter, here
  to rename the active row, and [`VirtualList::reorderable`] receives drags
  and Alt with an arrow as one [`ListDrop`] whose position names keys, which
  the callback applies to the records.
- **Hidden selection.** A filter never prunes the selection. While the list
  has focus it moves the active row off a hidden row; while the user types
  in the field, [`CollectionFilter::hidden_active`] decides, and
  [`HiddenActive::Clear`] leaves no row active once the active row is
  hidden. Application writes and a filter that hides every row while the
  list has focus can still leave a hidden active row, so the Delete button
  below stays guarded: deriving `ListFilter::items()` with
  [`ListSelection::active`] through [`ReadSignal::combine`] and
  [`ListItems::index_of`] tells whether the active row is shown, and Delete
  is enabled only then.
- **Renaming.** The title is an [`InlineText`] in
  [row mode](InlineText::in_row): a single press on it selects the row, as a
  press elsewhere in the row does, and a double click renames it. Enter on
  the list renames the active row: `on_activate` finds the row's title below
  the list and sends it [`TextCommand::BeginEdit`]. Enter in the editor saves
  and gives focus back to the list.

[`ListItems::build`] has no state owner, and the list describes all its
mounted rows again whenever a change of the records replaces the source, and
also whenever a scroll or resize mounts or unmounts another row. The row's
checkbox and title are therefore [controlled](Checkbox::controlled): each
takes the record's value from the row's description and proposes the user's
change to its callback, which writes it to the records. They bind nothing,
so describing the row again with the same value leaves an open draft alone,
and the changed record shows after the next flush. The row's
[`ProgressBar`] is a display control: it takes the record's status with
[`ProgressBar::new`] and needs neither a binding nor a callback, so a new
status in the records shows after the next flush too. An editing control
without a controlled form uses one of the two advanced forms [`ListItems::build`]
describes: a per-row binding from [`Signal::sibling`], which suits a control
without a draft, since every description of the rows gives it a new binding,
or a retained row component, which makes its binding once and writes each
new value to it, so a draft survives.

```rust
use pert_ui::prelude::*;
use std::mem;

// Signal values are compared when written and cloned when read.
#[derive(Clone, PartialEq)]
struct Task { id: u64, title: String, done: bool, progress: ProgressStatus }

/// The records as rows: a copy for reading, and the signal to write back to.
fn task_rows(tasks: Vec<Task>, updates: Signal<Vec<Task>>) -> ListSource {
    DataSource::new(tasks).search_text(|task| task.title.clone())
        .list_rows(|task| task.id.to_string(), move |task| {
            // Controlled: the row's description carries the record's values.
            let (store, id) = (updates.clone(), task.id);
            let check = Checkbox::controlled(task.done, "Done", move |_, done| {
                edit(&store, id, |task| task.done = done)
            });
            let store = updates.clone();
            // In row mode a single press reaches the row and selects it.
            let title = InlineText::controlled(task.title.clone(), move |_, title| {
                edit(&store, id, |task| task.title = title.to_owned())
            })
            .in_row(true);
            // A display control takes the record's value itself.
            let progress = ProgressBar::new(task.progress);
            // The list keys the row with the task's key.
            Row::new([
                check.key("done"),
                title.key("title").with_grow(1),
                progress.key("progress"),
            ])
        })
}

fn edit(store: &Signal<Vec<Task>>, id: u64, change: impl FnOnce(&mut Task)) -> Result<(), RuntimeError> {
    store.update(|tasks| {
        if let Some(task) = tasks.iter_mut().find(|task| task.id == id) {
            change(task);
        }
    })
}

/// Applies a drop to the records: the dropped tasks move, in their order, to
/// the position, which names a key of the rows shown.
fn reorder(store: &Signal<Vec<Task>>, drop: &ListDrop<'_>) -> Result<bool, RuntimeError> {
    let (mut moved, mut rest): (Vec<Task>, Vec<Task>) = store
        .get()?
        .into_iter()
        .partition(|task| drop.items().contains(&task.id.to_string()));
    let at = |key: &str| rest.iter().position(|task| task.id.to_string() == key);
    let index = match drop.position() {
        ListDropPosition::Before(key) => at(key),
        ListDropPosition::After(key) => at(key).map(|index| index + 1),
        ListDropPosition::End => Some(rest.len()),
        _ => None,
    };
    let Some(index) = index else { return Ok(false) }; // refused
    rest.splice(index..index, mem::take(&mut moved));
    store.set(rest)?;
    Ok(true)
}

/// What the test below reaches: the records, the mounted root, the selection,
/// the filter and whether the active row is shown.
struct TaskList {
    tasks: Signal<Vec<Task>>,
    root: WidgetId,
    selection: ListSelection,
    filter: ListFilter,
    selected_shown: ReadSignal<bool>,
}

fn build(ui: &mut Runtime) -> Result<TaskList, RuntimeError> {
    let task = |id, title: &str| Task {
        id,
        title: title.to_owned(),
        done: false,
        progress: ProgressStatus::Idle,
    };
    let tasks = ui.signal(vec![
        task(1, "Buy milk"),
        task(2, "Write the plan"),
        task(3, "Ship it"),
    ]);
    let store = tasks.clone();
    let source = tasks.map(move |all| {
        task_rows(all.clone(), store.clone())
    })?;
    let selection = ListSelection::new(ui, SelectionMode::Single);
    let filter = ListFilter::new(ui, source)?.selection(selection.clone());
    let selected_shown =
        ReadSignal::combine((filter.items(), selection.active()), |(rows, active)| {
            active.as_deref().is_some_and(|key| rows.index_of(key).is_some())
        })?;
    let (order, remove, active) = (tasks.clone(), tasks.clone(), selection.active());
    let list = VirtualList::new(filter.items(), 32.0)?
        .selection(selection.clone())
        // Enter renames the active row. The callback's context is the list's, and
        // the row's title is found below it by the row's key.
        .on_activate(|cx, key| {
            let (list, key) = (cx.id(), key.to_owned());
            cx.defer(move |ui| {
                let Some(title) = ui.find(&list, &[key.as_str(), "title"])? else {
                    return Ok(());
                };
                ui.text_command(&title, TextCommand::BeginEdit).map(|_| ())
            })?;
            Ok(())
        })
        .reorderable(move |_, drop| reorder(&order, drop));
    let delete = Button::new("Delete", move |_| {
        let Some(key) = active.get()? else { return Ok(()) };
        remove.update(|tasks| tasks.retain(|task| task.id.to_string() != key))
    })
    .enabled(&selected_shown);
    let root = ui.mount_tree(Column::new([
        CollectionFilter::new(ui, filter.clone(), Element::new("list", list))
            .hidden_active(HiddenActive::Clear)
            .key("tasks")
            .with_grow(1),
        delete.key("delete"),
    ]).key("app"))?;
    Ok(TaskList { tasks, root, selection, filter, selected_shown })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::testing::*;
    use std::time::Duration;

    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let TaskList { tasks, root, selection, filter, selected_shown } = build(&mut ui)?;
    ui.flush(Duration::ZERO)?;
    let press = |ui: &mut Runtime, key| -> Result<(), RuntimeError> {
        ui.key_input(key, KeyAction::Press)?;
        ui.key_input(key, KeyAction::Release)?;
        Ok(())
    };
    let ids = |tasks: &Signal<Vec<Task>>| -> Result<Vec<u64>, RuntimeError> {
        Ok(tasks.get()?.iter().map(|task| task.id).collect())
    };

    // Select the first row and move it down with Alt+Down.
    let list = ui.find(&root, &["tasks", "list"])?.ok_or("the list")?;
    ui.focus(&list)?;
    press(&mut ui, KeyCode::ArrowDown)?;
    ui.key_input(KeyCode::AltLeft, KeyAction::Press)?;
    press(&mut ui, KeyCode::ArrowDown)?;
    ui.key_input(KeyCode::AltLeft, KeyAction::Release)?;
    assert_eq!(ids(&tasks)?, [2, 1, 3]);

    // Enter renames the active row once the next flush runs the deferred
    // command. The draft survives a change to another record, and Enter saves
    // it and gives focus back to the list.
    press(&mut ui, KeyCode::Enter)?;
    ui.flush(Duration::ZERO)?;
    ui.text_input("Buy oat milk")?; // replaces the selected title
    edit(&tasks, 3, |task| task.done = true)?;
    ui.flush(Duration::ZERO)?;
    press(&mut ui, KeyCode::Enter)?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(tasks.get()?[1].title, "Buy oat milk");
    assert_eq!(ui.focused(), Some(list.clone()));

    // The checkbox proposes the change, which its callback writes to the record.
    let check = ui.find(&root, &["tasks", "list", "1", "done"])?.ok_or("a checkbox")?;
    ui.focus(&check)?;
    press(&mut ui, KeyCode::Space)?;
    assert!(tasks.get()?[1].done);

    // A new status in the records shows in the row's bar after the flush.
    edit(&tasks, 2, |task| task.progress = ProgressStatus::Succeeded)?;
    ui.flush(Duration::ZERO)?;
    let bar = ui.find(&list, &["2", "progress"])?.ok_or("a progress bar")?;
    let described = Driver::new(&mut ui).semantics(&bar)?.description;
    assert_eq!(described.as_deref(), Some("succeeded"));

    // A press on another row's title selects that row; a double click on a
    // title renames it. The driver's clicks are one frame apart.
    let title = |ui: &Runtime, key| ui.find(&root, &["tasks", "list", key, "title"]);
    let write = title(&ui, "2")?.ok_or("a title")?;
    let ship = title(&ui, "3")?.ok_or("a title")?;
    let mut driver = Driver::new(&mut ui);
    driver.click(&write)?;
    assert_eq!(selection.active().get()?.as_deref(), Some("2"));
    driver.click(&ship)?;
    driver.click(&ship)?;
    driver.type_text("Ship it today")?;
    driver.key(KeyCode::Enter)?;
    assert_eq!(tasks.get()?[2].title, "Ship it today");
    assert_eq!(selection.active().get()?.as_deref(), Some("3"));

    // Typing in the field hides the active row, which leaves no row active,
    // so Delete is disabled.
    let field = driver.find(&root, &["tasks", "filter-field", "filter"])?;
    driver.runtime_mut().focus(&field)?;
    driver.type_text("milk")?;
    assert_eq!(filter.counts().get()?.shown, 1);
    assert_eq!(selection.active().get()?, None);
    assert!(!selected_shown.get()?);
    Ok(())
}
```

A single press on a title selects its row, a double click renames it, and
Enter on the list renames the active row; with the label's default press
behavior a press would focus the title instead and the row would never see
it. The [inventory
example](https://github.com/pertyjons/pert-ui/blob/main/examples/inventory/src/main.rs)
applies the controlled checkbox to a table's checkbox column, and a
[`Table`] edits text cells in place through its own editor instead.

# Button rows that keep list navigation

A row built as a [`Button`] opens on a matching primary press/release, and Enter on the list
runs [`VirtualList::on_activate`]. The press belongs to the Button, so the
list neither makes that row active nor takes focus: the Button keeps focus,
the arrows bubble to the list and move its active row, and Enter presses the
focused Button again, opening the clicked row rather than the active one. For
the arrows and Enter to continue from the opened row, the row's callback
makes it active with [`ListSelection::set_active`] and requests focus for the
list with [`EventContext::request_focus_for`]. With
[`VirtualList::item_tab_stops`] off, as below, the rows are no Tab stops, and
the keyboard reaches them through the list's arrows and Enter.

That callback needs the list's [`WidgetId`]. Mount the list over an empty
source, find it, then publish the rows holding its ID. A `WidgetId` does not
keep the list mounted, so the rows form no ownership cycle, and focus
requested for a list that was unmounted meanwhile is ignored without an
error; a list mounted again under the same key is a new identity, for which
the rows are published again. An application whose rows should hand focus to
the editor they open requests focus for that editor instead and leaves the
list; that is a different policy, chosen explicitly.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

/// The rows before the list's ID is known.
struct NoRows;
impl ListItems for NoRows {
    fn len(&self) -> usize { 0 }
    fn key(&self, _index: usize) -> Option<String> { None }
    fn build(&self, _index: usize) -> Option<RowItem> { None }
}

/// Opens a file from its row Button, then hands the keyboard to the list.
struct Files {
    names: Vec<String>,
    list: WidgetId,
    selection: ListSelection,
    opened: Signal<Vec<String>>,
}
impl ListItems for Files {
    fn len(&self) -> usize { self.names.len() }
    fn key(&self, index: usize) -> Option<String> { self.names.get(index).cloned() }
    fn build(&self, index: usize) -> Option<RowItem> {
        let name = self.names.get(index)?.clone();
        let (list, selection, opened) =
            (self.list.clone(), self.selection.clone(), self.opened.clone());
        let open = Button::new(format!("Open {name}"), move |cx| {
            opened.update(|opened| opened.push(name.clone()))?;
            // The arrows and Enter continue from this row, on the list.
            selection.set_active(Some(name.clone()))?;
            cx.request_focus_for(&list)
        });
        Some(open.into()) // the list keys the row with its name
    }
}

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
let selection = ListSelection::new(&ui, SelectionMode::Single);
let opened = ui.signal(Vec::<String>::new());
let rows = ui.signal(ListSource::new(NoRows));
let activated = opened.clone();
let list = VirtualList::new(rows.read_only(), 32.0)?
    .selection(selection.clone())
    .item_tab_stops(false)
    .on_activate(move |_, name| activated.update(|opened| opened.push(name.to_owned())));
let root = ui.mount_tree(Column::new([
    Label::new("Recent files").key("title"),
    list.key("files").with_grow(1),
]).key("app"))?;
let list = ui.find(&root, &["files"])?.ok_or("the list")?;
let names = ["alpha", "beta", "gamma"].map(String::from).to_vec();
rows.set(ListSource::new(Files { names, list: list.clone(), selection, opened: opened.clone() }))?;

let mut driver = Driver::new(&mut ui);
driver.settle()?;
let alpha = driver.find(&list, &["alpha"])?;
driver.click(&alpha)?; // opens alpha and focuses the list
driver.key(KeyCode::ArrowDown)?;
driver.key(KeyCode::Enter)?; // on_activate opens beta
assert_eq!(opened.get()?, ["alpha", "beta"]);
assert_eq!(driver.runtime().focused(), Some(list));
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Editing cells in a table

A [`Table`] has an active cell: the selection's active row and
[`TableController::active_column`]. [`Table::on_activate`] runs on Enter with
the row and column keys. To edit cells in place, mark columns
[`TableColumn::editable`], answer [`TableItems::editable`] for cells that
cannot be edited now, and give the table a [`Table::cell_editor`] that builds
the editor for one cell from a [`CellEdit`]: a [`TextField`],
[`IntegerInput`], [`DecimalInput`] or [`Select`] built with
[`CellEdit::session`], its signals created through [`CellEdit::owner`].
Enter, F2, a double-click or typing begins an edit. The table hosts the
editor in the cell and keeps the row mounted while the edit is open.
By default Enter and Escape return to the table. Tab and Shift+Tab open the
next or previous editable cell. For data entry down one column use
`.enter_advance(EnterAdvance::NextRow)` on [`Table`]. After a save this
starts from the edited key in the new display order and skips locked cells.
[`Table::enter_advance`] also supports moving up or following Tab order.
A removed row or a missing destination ends the edit. The editor writes the value: publish the plain
cell's new content from its save callback, and [`Table::on_edit_end`]
reports the end of each edit. A save that sorts or filters the source can
move the edited row out of view, and the table does not follow it; call
[`TableController::reveal`] with its key if it should stay visible.
[`ListSelection`] keeps selected keys that a filtered source no longer
shows, so enable row commands from the rows the action can reach.

A table's row height is fixed and a cell gives its content at most that
height, so choose it for the tallest content: at least the theme's
`ControlHeight` with controls or an editable column, since every single-line
control and editor measures that, or one line of body text for text with
[`TextOverflow::Ellipsis`]. An application that switches density uses the
largest preset's `ControlHeight`, because a mounted table keeps its height.
In debug builds validation reports content taller than its row as
[`ValidationCode::ExceedsFixedHeight`]. A cell's content is addressed as
`<table>/<row key>/<column key>/<content key>`, and a test clicks a column
title with [`Driver::click_item`](crate::testing::Driver::click_item).

On a wide table, use `Table::new(&state, row_height)?.frozen_columns(1)`
to keep the first column visible while the others scroll. Leave the identifier
column immovable to keep that key first. Freezing follows positions when
the user moves columns. Narrow windows temporarily release frozen positions
so the remaining columns stay reachable. See [`Table::frozen_columns`].

Enable [`Table::cell_ranges`] to drag across cells or hold Shift while
clicking or moving with arrows. The [`TableController::cell_range`] signal
gives both corners by key and display index, even when the starting row
has scrolled away. For example, `range.anchor.row_index.abs_diff(range.end.row_index) + 1`
counts the rows in either direction. Keep row commands bound to
[`ListSelection`]. A rectangle can cover rows outside the row selection.

A sortable header passes a [`TableSort`] to the application. Compare the
chosen field, then use [`TableSort::apply`] to apply the direction. With a
stable sort, equal records keep their previous order. For an explicit ID
tie-break, use `sort.apply(field_order.then(id_order))` to reverse both or
`sort.apply(field_order).then(id_order)` to keep IDs ascending. Publish the
ordered records through [`TableController::set_source`].

# A progress column

A [`ProgressBar`] prefers three themed control widths, 192 logical pixels at
Standard, which a table cell is often narrower than once a percentage sits
beside it. With a growth weight in a [`Row`] beside the label, the bar takes
what the label leaves and, in a narrower cell, gives up the difference down to
no width, so the percentage stays in the cell. The cell describes the record's
status with [`ProgressBar::new`], since [`TableItems::cell`] runs again
whenever the table describes its rows.

```rust
use pert_ui::prelude::*;
use pert_ui::Viewport;
use std::time::Duration;

let rows = DataSource::new([("render", 42_u64), ("upload", 100)]).table_rows(
    |job| job.0.to_owned(),
    |&(name, done), column| {
        Some(match column {
            "name" => Label::new(name).key("title"),
            "progress" => Row::new([
                ProgressBar::new(ProgressStatus::of(done, 100)).key("bar").with_grow(1),
                Label::new(format!("{done}%")).key("percent"),
            ])
            .key("cell"),
            _ => return None,
        })
    },
);
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
let jobs = TableController::new(
    &ui,
    ListSelection::new(&ui, SelectionMode::Single),
    [
        TableColumn::new("name", "Job").width(Length::from(120)),
        TableColumn::new("progress", "Progress").width(Length::from(160)),
    ],
    rows,
)?;
let table = ui.mount_tree(Element::new("jobs", Table::new(&jobs, 28.0)?))?;
ui.flush(Duration::ZERO)?;
let row = ui.find_descendant(&table, "render")?.ok_or("mounted")?;
// The width and the right edge of a component of the row.
let span = |key: &str| -> Result<(f32, f32), Box<dyn std::error::Error>> {
    let id = ui.find_descendant(&row, key)?.ok_or("mounted")?;
    let bounds = ui.bounds(&id)?.ok_or("laid out")?;
    Ok((bounds.width(), bounds.x() + bounds.width()))
};
let ((_, cell_end), (bar, _), (_, percent_end)) = (span("cell")?, span("bar")?, span("percent")?);
assert!(bar < 192.0, "the bar gave up width");
assert!(percent_end <= cell_end, "the percentage stays in the cell");
#[cfg(debug_assertions)]
assert!(ui.validation_report().issues.is_empty(), "nothing escapes its cell");
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Folder browsing and data the host supplies

[`FileBrowser`] shows a path bar, a filter, a folder tree and the current
folder's entries over a [`FileBrowserController`], and performs no
filesystem I/O itself. The controller's request callback receives a
[`DirectoryRequest`] whenever a folder must be listed. List it on your own
worker thread, for example with [`list_directory`], and hand the response
back to [`FileBrowserController::deliver`] through a [`Mailbox`]. A response
superseded by a newer request, or for a folder the user has left, is dropped
as stale, and a failed listing shows as an error row.
[`FileBrowserController::selected_paths`] reports the selection, and
`on_open` receives the files the user activates. Typing in the list or the tree
finds a row by the start of its name.

[`FileBrowser::actions`] adds buttons and keys to type a path, show hidden files
and list the folder again; a [`FileDialog`] always has them. Tell the browser
where `~` leads with [`FileBrowserController::set_home`], since the library looks
nothing up. [`list_directory`] marks the entries the platform hides; mark your own
with [`DirectoryEntry::with_hidden`]. A browser shows them until
[`FileBrowserController::set_show_hidden`] says otherwise:

```rust
use pert_ui::prelude::*;

let ui = Runtime::with_fonts(FontSource::none());
let browser = FileBrowserController::new(
    &ui,
    ListSelection::new(&ui, SelectionMode::Single),
    ["/projects"],
    |_request| {},
)?;
browser.set_home("/home/ada")?;
browser.set_show_hidden(false)?;
let _view = FileBrowser::new(&browser, 24.0)?.actions(true).key("files");
# Ok::<(), Box<dyn std::error::Error>>(())
```

Each entry may carry its size and modification time
([`DirectoryEntry::with_size`], [`DirectoryEntry::with_modified`]), which
[`list_directory`] fills in; the list shows them in columns while it is wide
enough and leaves an unknown value blank. Pressing a column title, or Enter
on it after tabbing to the titles, sorts by that column and a second press
turns the direction; [`FileBrowserController::sort`] holds the choice, which
the application may also set. Directories stay first and unknown values
last. Times show as UTC until the application installs a format for the
user's time zone with [`FileBrowserController::set_time_format`]:

```rust
use pert_ui::prelude::*;
use std::time::SystemTime;

let ui = Runtime::with_fonts(FontSource::none());
let browser = FileBrowserController::new(
    &ui,
    ListSelection::new(&ui, SelectionMode::Single),
    ["/projects"],
    |_request| {},
)?;
browser.sort().set(EntrySort::new(EntryColumn::Size, SortDirection::Descending))?;
// An application with a calendar library formats local time here.
browser.set_time_format(|time: SystemTime| {
    let age = SystemTime::now().duration_since(time).unwrap_or_default();
    format!("{} h ago", age.as_secs() / 3600)
})?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

A custom component that loads data through its host the same way uses the
bookkeeping the file browser is built on: a [`RequestTracker`] issues a
[`RequestTicket`] per key and tells whether a result that comes back is still
current, superseded by a newer ticket, settled (cancelled or already applied)
or foreign. The component completes a ticket after applying its result and
leaves it pending when applying fails, so a retry can apply it.

# Asking for a file

[`FileDialog`] is that browser with what choosing a file needs around it: a
name field, a file-type selector, a line for refusals and confirm and cancel
buttons. A [`FileDialogController`] holds its session. Create it once, with
the roots and the request callback a browser takes, and mount a
[`FileDialog::in_window`] (modal to the window) or [`FileDialog::in_view`]
(confined to its anchor's region) around the view it belongs to. Creating the
controller asks the host for nothing.

Each use opens a session with a [`FileDialogRequest`]: the
[`FileDialogMode`] (one file, several files, a folder, or a name to save
under), and optionally a title, the [`FileFilter`]s offered, a starting folder
and a suggested name. The session ends once, and its [`FileDialogOutcome`]
stays with the controller until [`FileDialogController::take_outcome`], so it
is not lost when the dialog is removed. To act on it when the session ends,
give the dialog [`FileDialog::on_outcome`], which takes the outcome and calls
the application with it; or bind [`FileDialogController::status`] and take the
outcome yourself.

```rust
use pert_ui::prelude::*;
use pert_ui::Viewport;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(900.0, 700.0, 1.0)?)?;
// A real host lists on a worker and delivers through a Mailbox.
let requests = Rc::new(RefCell::new(Vec::new()));
let queue = requests.clone();
let files = FileDialogController::new(&ui, ["/projects"], move |request| {
    queue.borrow_mut().push(request)
})?;
ui.mount_tree(Element::new(
    "document",
    FileDialog::in_window(&ui, &files, Element::new("view", Label::new("Document"))),
))?;

files.open(
    FileDialogRequest::new(FileDialogMode::SaveFile)
        .title("Export drawing")
        .filters([
            FileFilter::new("svg", "SVG drawing", ["svg"])?,
            FileFilter::new("png", "PNG image", ["png"])?,
        ])?
        .suggested_name("drawing")?,
)?;
ui.flush(ui.now())?;
let request = requests.borrow_mut().remove(0);
files.deliver(request.respond(Ok(vec![
    DirectoryEntry::new("/projects/old.svg", EntryKind::File),
])))?;

// The user confirms the suggested name; the selected type completes it.
assert!(files.accept()?);
let Some(FileDialogOutcome::Accepted(selection)) = files.take_outcome()? else {
    panic!("the session was accepted");
};
assert_eq!(selection.paths(), [PathBuf::from("/projects/drawing.svg")]);
assert_eq!(selection.filter(), Some("svg"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Confirming is refused in place, with a message, for an entry that cannot be
used, and a save over a listed file asks first; the session continues either
way. [`FileDialogController`] documents what each mode accepts. An accepted
path says what the user chose in a listing that may be out of date: whether
it can be read or written is for the application to find out when it acts.

To start each dialog where the user last was, create one
[`FileDialogMemory`], give it to the controller with
[`FileDialogController::with_memory`] and name each purpose with
[`FileDialogRequest::context`]. An accepted session records its folder and
file type under that purpose and adds the folder to the recent ones the
dialog lists; a remembered folder that is gone gives way to its parent, and
so on upward, until a folder lists or fails for another reason, such as a
permission. The memory is yours to store:
[`FileDialogMemory::encode`] after an accepted outcome,
[`FileDialogMemory::decode`] at startup. The memory also keeps the entry
list's sort and whether hidden files show, for every purpose, when a session
changed them. A dialog leaves hidden files out until the user shows them, or from
the start with [`FileDialogRequest::show_hidden`]. Its time format is set with
[`FileDialogController::set_time_format`], and `~` in a typed path with
[`FileDialogController::set_home`]. Folders the application knows, such as a
projects directory, are offered as [`FilePlace`]s through
[`FileDialogController::places`].

```rust
use pert_ui::prelude::*;

let ui = Runtime::with_fonts(FontSource::none());
let memory = FileDialogMemory::decode("pert-ui-file-dialog-memory 3\nsort modified descending\n")?;
let files = FileDialogController::new(&ui, ["/projects"], |_request| {})?.with_memory(&memory);
files.places().set(vec![FilePlace::new("Projects", "/projects")?])?;
let request = FileDialogRequest::new(FileDialogMode::OpenFile).context("open-project")?;
assert_eq!(memory.last_folder(request.context_key()), None);
assert_eq!(
    memory.last_sort(),
    Some(EntrySort::new(EntryColumn::Modified, SortDirection::Descending))
);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The dialog offers New folder when the host can create one. Give the
controller a handler with [`FileDialogController::on_file_operation`]: it
takes each [`FileOperationRequest`] to whatever performs it and returns an
error when it cannot take the request, which the dialog shows at once. The
host answers with [`FileOperationRequest::respond`] and delivers the answer
on the UI thread with [`FileDialogController::deliver_operation`], as
listings are delivered. [`FileDialogController::new_folder_permission`]
binds whether creating is allowed.

```rust
use pert_ui::prelude::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

let ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
// A real host sends the request to a worker and delivers through a Mailbox.
let asked = Rc::new(RefCell::new(Vec::new()));
let queue = asked.clone();
let files = FileDialogController::new(&ui, ["/projects"], |_request| {})?
    .on_file_operation(move |request| {
        if queue.borrow().len() == 8 {
            return Err(FileOperationError::new(
                FileOperationErrorKind::Unavailable,
                "busy, try again",
            ));
        }
        queue.borrow_mut().push(request);
        Ok(())
    })?;

// Later, with a request the dialog made and the host has performed:
if let Some(request) = asked.borrow_mut().pop() {
    assert_eq!(request.operation().target(), PathBuf::from("/projects/new"));
    let delivery = files.deliver_operation(request.respond(Ok(())))?;
    assert_eq!(delivery, OperationDelivery::Applied);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

A picker with another shape can be composed from the same parts: a [`Dialog`]
around a [`FileBrowser`] whose controller comes from
[`FileBrowserController::new_idle`], with
[`FileBrowserController::set_entry_predicate`] for the file types and
[`FileBrowserController::listing`] and
[`FileBrowserController::shown_entries`] for what the folder holds and shows,
and [`FileBrowserController::select_entry`] to point at an entry by its path.

# Revealing, searching and navigating

To send the user to a target that may be hidden, in an unselected tab, a
collapsed section, a custom container that opts in or a scrolled-away row,
call [`Runtime::reveal`] or [`Runtime::reveal_and_focus`], or queue it from a
component with [`EventContext::request_reveal`] or
[`EventContext::request_reveal_and_focus`] and observe the receipt: the
outcome says whether the target was revealed, focused or refused, and where.
[`Runtime::reveal_child`] selects a tab by key, and [`Tabs::on_select`]
reports each selection with its [`ChangeOrigin`]. For a virtualized row,
call its controller's `reveal` with the row's key and reveal the
[`WidgetId`] its receipt reports once the row is mounted. An internal link
is a [`Link`] whose action requests a reveal, and a [`Breadcrumb`] reports
the key of the segment the user activates.

[`Runtime::content_search`] searches the application's own content for a
[`ContentQuery`]: the semantic names and values components report, hidden
pages and collapsed sections included, and the rows of a collection whose
source answers `text`. Each step of the returned cursor does at most the
query's work budget and returns at most its result limit, and a search whose
content changed since its last step reports that it is stale.
[`Element::with_searchable`] excludes a subtree, and a concealed field's
value is never matched. [`Runtime::jump_to_content`] reveals and focuses a
hit, mounting its row first; a row the collection mounts only later comes
back as [`ContentJump::Pending`], which [`Runtime::resume_content_jump`]
finishes. To offer content in a [`QuickPick`] beside commands, list
[`ContentQuery::everything`].

[`NavigationHistory`] records the places an application visits, with back
and forward movement like a browser: record a visit when the user navigates,
and restore the entry that going back or forward returns yourself, for
example with [`Runtime::reveal_child`]. Record only [`ChangeOrigin::User`]
changes, so the history's own restorations are not recorded.
[`HistoryNavigator`] presents the history as a browser does, with back and
forward buttons and a searchable list of the visited places; wrap the
content in [`HistoryButtons`] for the mouse's side buttons, and register
[`KeyChord::navigate_back`] and [`KeyChord::navigate_forward`] as commands.

# Zoomable content

[`ZoomView`] places components at content-space points and lets the user pan and
zoom them uniformly with the wheel, pinch gestures and the keyboard, within
[`ScaleLimits`]; a [`ZoomController`] reads and sets the view from application code,
serves one mounted view at a time, and the view is part of the workspace. Views that zoom one axis at a time, such
as timelines and plots, map their own positions with an [`AxisMapping`] per axis
and draw undistorted. [`AxisMapping::ticks_from`] selects from your own
intervals when decimal steps do not fit your ruler. Custom containers scale and offset their children through
[`Component::child_transform`] with a [`ViewTransform`]; clipping, hit testing and
focus reveal follow it.

# Drag and drop

A component starts a drag session from a held pointer button with
[`EventContext::start_drag`], offering a typed [`DragPayload`], the permitted
[`DropOperations`] and a [`DragPreview`]. Components under the pointer receive
[`Component::drag_event`] and answer with a [`DropResponse`]; on [`DragPhase::Drop`] the target
performs the application edit, and the source learns the outcome in
[`Component::drag_finished`]. Escape and focus loss cancel. Reorderable lists,
trees and tabs, and tab detachment, use the same public contract.


## Retained state notifications

`Accordion::on_change` receives an `ExpansionChange`, the open keys and their
`ChangeOrigin`, after layout settles. User input, reveal, restoration and
redescription can all change the open set. Initial expansion and restoration before first preparation are silent.
A handler may write signals; failure is observable without rollback or replay.

FloatingWindow placement builders store initial description data, so construction
from `UpdateContext` does not write signals. Extracting the controller before
calling the builders still addresses that window; programmatic placement wins
over initial geometry. Same-key redescription keeps the mounted controller.

A `ListController` addresses one mounted list at a time, including hidden lists.
Reuse it for another list only after the prior one is removed.
On a list or table, `controller.reveal(key)?` scrolls just enough to show
the row. Use `controller.reveal_aligned(key, RevealAlignment::Center)?`
to center a search hit without moving keyboard focus or selection.
`Start` and `End` align the row with the corresponding viewport edge.
All three placements respect scroll limits and apply once per request.

To highlight rows without moving the selection, call
`controller.set_row_markers([("sample-2".into(), ColorRole::Warning)])?`.
List, table and tree controllers draw stripes for the supplied keys as they
come into view. Leave the leading edge clear of opaque content so the
stripe shows. The markers follow the keys through sorting and filtering.
Each call replaces the whole set. Use `controller.set_row_markers([])?` to
clear it. Include a text equivalent in the row for meaningful status.

For a growing log, call `controller.set_follow_end(true)?` on a list, table
or tree controller. The viewport follows the displayed order, so filtering
and sorting determine which row is last. Scroll away to read earlier rows
while new data arrives. Scroll back to the end or call the same method again
to resume. Pass `false` to stop without moving. Bind a status label to
`controller.scroll_position()`. After the first layout, its `ListScroll`
reports the offset, maximum, viewport length and follow state. Use
`at_end()` for geometry and `ListFollow::Paused` to enable a resume button.
A paused view can still fit all rows after filtering.

Committed scroll,
divider, region, label-column and window geometry is reported live through
`ScrollArea::on_scroll`, `SplitPane::on_resize`, `RegionLayout::on_resize`,
`PropertyGrid::on_resize`, `FloatingWindow::on_frame` and the `Geometry` kind of
`ToolWindowLayout::on_change`, each with its `ChangeOrigin`, once per flush and
never for previews or cancelled gestures; it also stays workspace and inspection
state.
