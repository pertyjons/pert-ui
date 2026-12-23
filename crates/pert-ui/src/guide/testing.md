A headless test builds the application's content on a [`Runtime`], drives it
through the input the native host delivers and reads what it shows through
inspection. It needs no window, GPU or operating-system service. One `use` block
covers ordinary input, semantic inspection and capture:

```rust
# #![allow(unused_imports)] // the two globs alone, shown for reference
use pert_ui::prelude::*;
use pert_ui::testing::*;
```

Native [`App::new`] defaults to operating-system fonts via `system_fonts()`,
which depends on installed host fonts and fails with `TextError::NoFont` in
fontless environments. [`Runtime::with_fonts`] takes a [`FontSource`]
explicitly so tests stay reproducible everywhere: use `FontSource::none()` when
a test never lays out text, or pin deterministic font bytes with
`FontSource::fixed(...)` (and `App::fonts(...)` for [`HeadlessApp`]). The
examples below add `pert-ui-noto = "0.3.202"` under `[dev-dependencies]` in
`Cargo.toml` for deterministic Noto Sans and Noto Sans Mono bytes.

[`testing`](crate::testing) holds [`Driver`](crate::testing::Driver), which
clicks a component or an item a component draws itself, such as a table's
column title, types, presses keys and chords, clears focus and settles after each
step, checks that a window stays quiet over an interval and lists a list's
rows in order, its
[`TestError`](crate::testing::TestError), and the other names a test writes:
the [`Viewport`] every harness sets, key, focus and pointer input by hand,
what the driver's steps return, semantics, the query names and the
[`QueryResult`] a query returns, development validation, and the capture
names; with `cpu` it adds [`CpuRenderer`] and its [`CpuRenderError`], and with
`native` it adds [`HeadlessApp`]. The module is closed: every type those names
take, return or hold is in `testing` or the prelude, so a test that writes such
a type, such as a helper's return type, needs no other import. The exceptions
are records a test reads by field or passes on: the window, event, parameter
and source answers of a query are in [`inspection`](crate::inspection), and a
host's records, such as its physical surface size and key routing, in
[`host`](crate::host). A test of a custom widget's drawing also imports
`pert_ui::component::{DisplayList, DrawCommand}` for `Runtime::paint`'s scene
and commands; those belong to the component contract. The testing glob covers
the listed input and observation operations, while other runtime services use
their thematic modules.

# Reading what the runtime shows

A test holds the [`WidgetId`] its code mounted, or finds one by key path with
[`Runtime::find`]. What the component shows is one [`Runtime::query`] with
[`Selector::id`] of its [`Runtime::inspection_id`]: a single lookup, not a
search of a whole snapshot. [`Driver::semantics`](crate::testing::Driver::semantics)
is that query for the [`Semantics`]. Static text, a label's or a button's, is
the semantic name; an editable or stateful control's content is the value.
Empty text is no name: an empty label's `name` is `None`, not `Some("")`.
A plain empty TextField or TextArea instead reports
`Some(SemanticValue::Text(String::new()))`: `Text` owns a `String`. A protected
editor omits its value. An ordinary keyed `Form`, `Field` or `ScrollArea`
contributes its key to a child's address, like a keyed Column; internal
structural wrappers do not. A custom `Element::structural` declaration can
explicitly remove that element's segment.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

/// The semantics of the component at `path` under `root`.
fn semantics_at(
    driver: &Driver<'_>,
    root: &WidgetId,
    path: &[&str],
) -> Result<Semantics, TestError> {
    driver.semantics(&driver.find(root, path)?)
}

/// One property of a component, from a query at full detail.
fn property(
    ui: &Runtime,
    id: &WidgetId,
    name: &str,
) -> Result<Option<InspectValue>, Box<dyn std::error::Error>> {
    let query = InspectionQuery::components(Selector::id(ui.inspection_id(id)?));
    let result: QueryResult = ui.query(&query.detail(Detail::Full));
    let component = result.components.first().ok_or("no such component")?;
    Ok(component.details.properties.get(name).cloned())
}

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
let name = ui.signal(String::from("Ada"));
let age = ui.signal(36_i64);
let root = ui.mount_tree(Element::new("form", Column::new([
    Element::new("title", Label::new("Profile")),
    Element::new("name", TextField::new(name.clone())),
    Element::new("age", IntegerInput::new(age.clone()).range(0, 150)?),
])))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;

assert_eq!(semantics_at(&driver, &root, &["title"])?.name.as_deref(), Some("Profile"));
let field = driver.find(&root, &["name"])?;
assert_eq!(driver.semantics(&field)?.value, Some(SemanticValue::Text("Ada".into())));

// A number input's draft is a property: typed, not yet committed.
let age_field = driver.find(&root, &["age"])?;
assert_eq!(semantics_at(&driver, &root, &["age"])?.role, SemanticRole::NumberInput);
driver.replace_text(&age_field, "37")?;
assert_eq!(property(driver.runtime(), &age_field, "dirty")?, Some(InspectValue::Bool(true)));
assert_eq!(age.get()?, 36);

// The same lookup by hand, at any detail.
let id = driver.runtime().inspection_id(&field)?;
let result = driver.runtime().query(
    &InspectionQuery::components(Selector::id(id)).detail(Detail::Geometry),
);
assert!(result.components[0].details.box_model.border_box.is_some());
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Composite parts

Application children keep their stable key paths through internal wrappers.
A composite may also expose controls it owns with [`Element::expose_part`].
Use [`Driver::exposed_parts`](crate::testing::Driver::exposed_parts) to list
that owner's available names and [`Driver::exposed_part`](crate::testing::Driver::exposed_part)
to select one. These names are exact scoped selectors; a slash in `title/file`
is literal. They are independent of semantic captions and workspace paths.
Finding parts does not settle, open a surface, change focus or select a window.
Retain the returned identity for input to that incarnation. For parts in another
window, select that window before sending input.

| Owner | Exposed names and next scope |
| --- | --- |
| Select, InlineSelect | `control` is the ComboBox; `options` is the list |
| Menu | `trigger` is its Button; `items` is its own row list |
| ContextMenu | `items` is its own row list; open through a context-menu request |
| MenuBar | `title/<menu-key>`; query that title for its menu's `items` |
| Menu, ContextMenu, menu title | `submenu/<row-key>`; query that panel for `items` |
| Editor with a clipboard menu | `clipboard`; query that scope for `items` |

A list part can be found while closed. Open its trigger or send a context-menu
request before clicking a row; reveal refuses a closed list. The component's
rustdoc has complete pointer examples. `Tabs` title items belong to the strip;
application content is still found by tab key. `Dialog` and `AlertDialog` keep
their existing `dialog` address segment for the described dialog content.

Internal structural composition forwards exposed names until another part or
an ordinary application child bounds the scope. The [custom widgets chapter](crate::guide::custom_widgets#exposing-composite-parts)
shows a complete external composite using that same contract.

Duplicate part names can be listed, but singular lookup refuses ambiguity.
A same-key redescription replaces or removes its part declaration without
remounting. Names do not by themselves invalidate layout or paint. An owned
inspection's `exposed_part` is descriptive metadata; it does not encode this
scope walk for remote tooling. Resolve on the UI thread and capture the
returned incarnation through the public inspection contract.

QuickPick and CommandPalette keep the addressable `surface` boundary: find
`["surface"]`, then query its `search` part, then that search's `clipboard`
if needed. MultiSelect's structurally composed search similarly bounds its
clipboard parts under `search`, rather than forwarding them to the chooser.

# Clicking

[`Driver::click`](crate::testing::Driver::click) reveals the target, opening a
closed container and scrolling it into view, then presses and releases the
primary button at the middle of its bounds and settles. A reveal that stops is
[`TestError::NotRevealed`](crate::testing::TestError::NotRevealed). The reveal
flushes, so a revealed target has bounds; a target without them would be the
driver's report of a broken layout invariant,
[`TestError::NotLaidOut`](crate::testing::TestError::NotLaidOut).
Whether the press reaches the target is not checked: a surface covering it is a
result to assert on.

The clock moves only by the settle, so two clicks at one point are 16 ms apart.
That is within [`ClickCounter::DEFAULT_INTERVAL`] (500 ms), so a built-in
control counts them as a double click, unless a press series was already
running at that point, which the two clicks then continue; a component with an
interval of its own counts by that interval. Two separate single clicks put
[`Driver::advance`](crate::testing::Driver::advance) beyond the component's
interval between them:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;
use std::time::Duration;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let clicks = ui.signal(0);
let counter = clicks.clone();
let button = ui.mount_tree(Element::new("add",
    Button::new("Add", move |_| counter.update(|n| *n += 1))))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.click(&button)?;
driver.advance(ClickCounter::DEFAULT_INTERVAL + Duration::from_millis(1))?;
driver.click(&button)?;
assert_eq!(clicks.get()?, 2);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A point that is not one component, such as a cell of a canvas the application
draws, takes [`Driver::click_at`](crate::testing::Driver::click_at);
[`Rect::center`] and [`Point::offset`] name places in a component's bounds.
[`Driver::drag`](crate::testing::Driver::drag) drags from one point to another,
and [`Driver::begin_drag`](crate::testing::Driver::begin_drag) returns a
[`PointerDrag`](crate::testing::PointerDrag) for a test that looks at the
application while the button is held, or cancels. A check that fails during the
drag leaves no button held. [`Driver::pointer`](crate::testing::Driver::pointer)
sends any other event, such as hover or the wheel, and settles.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(240.0, 60.0, 1.0)?)?;
let clicks = ui.signal(0_u32);
let click = clicks.clone();
let save = ui.mount_tree(Element::new("save", Button::new("Save", move |_| {
    click.update(|count| *count += 1)
})))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let middle = driver.runtime().bounds(&save)?.ok_or("not laid out")?.center();

// A press that leaves the button before the release does nothing.
let mut press = driver.begin_drag(middle)?;
press.move_to(middle.offset(0.0, 500.0)?)?;
assert_eq!(clicks.get()?, 0);
press.release()?;
assert_eq!(clicks.get()?, 0);

driver.click_at(middle)?;
assert_eq!(clicks.get()?, 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

[`Runtime::pointer_input`] sends one [`PointerEvent`] without settling, for a
test of what happens before the next flush.

# What can be seen and what receives a press

An inspection reports where a component was laid out and what its ancestors cut
off, without flushing, scrolling or moving focus. Three facts are separate:

- no [border box](BoxModelInspection::border_box): not laid out yet in the
  window it is in, so nothing is known about its place;
- an empty [clip](ValidationHints::clip): no visible area, as when scrolled
  out of view, although [`visible`](ComponentInspection::visible) is true; a clip smaller than the
  border box cuts part of it off;
- a clip equal to the border box: inside every clip, which still does not say
  that the pointer reaches it, since another component can lie over it.

Only input tells who receives input: assert on its effect, as below. Where an
effect does not name the component, [profile](Runtime::set_profiling) that one
event: each component it was given to has [`ProfileOperation::PointerButton`]
work, whose documentation says what is left out.
[`Driver::click`](crate::testing::Driver::click)
scrolls to its target first; to test the interface as it stands, click the point
with [`Driver::click_at`](crate::testing::Driver::click_at):

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
let pressed = ui.signal(None);
let button = |key: &'static str| {
    let pressed = pressed.clone();
    Element::new(key, Button::new("Add", move |_| pressed.set(Some(key))))
};
let root = ui.mount_tree(Element::new("list", ScrollArea::new(Element::new(
    "rows",
    Column::new([button("first"), button("second"), button("third")]),
))))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let first = driver.find(&root, &["rows", "first"])?;
let third = driver.find(&root, &["rows", "third"])?;

let ui = driver.runtime_mut();
let inspect = |ui: &Runtime, id: &WidgetId| -> Result<_, RuntimeError> {
    let query = InspectionQuery::components(Selector::id(ui.inspection_id(id)?));
    Ok(ui.query(&query).components.remove(0))
};
let hidden = inspect(ui, &third)?;
assert!(hidden.visible);
assert_eq!(hidden.details.validation.clip.map(|[_, _, _, height]| height), Some(0.0));
let shown = inspect(ui, &first)?;
assert_eq!(shown.details.validation.clip, shown.details.box_model.border_box);

// Pressing where each was laid out, without scrolling.
for (button, expected) in [(hidden, None), (shown, Some("first"))] {
    let [x, y, width, height] = button.details.box_model.border_box.ok_or("not laid out")?;
    let middle = Rect::new(x, y, width, height)?.center();
    Driver::new(ui).click_at(middle)?;
    assert_eq!(pressed.get()?, expected);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

The packaged
[`layout_checks` example](https://github.com/pertyjons/pert-ui/blob/main/crates/pert-ui/examples/layout_checks/main.rs)
has helpers to copy for this and for related checks: drags that are cancelled
without leaving a button held, alignment at any zoom, parts a component paints
itself, text that is cut off, comparing inspections and images, and replaying
recorded input.

# Typing and replacing text

[`Driver::type_text`](crate::testing::Driver::type_text) types at the caret of
the focused component. Focusing an editor does not move its caret, which is at
the start of the text before the first edit, so typing into a focused field
with text inserts before it.
[`Driver::replace_text`](crate::testing::Driver::replace_text) focuses the
editor, selects all of its text and types the new text, or presses Backspace
for empty text, since empty committed text inserts nothing. Both write what the
editor's own rules write: a plain field writes its binding at once, a field
with a normalizer or a length limit holds a draft until Enter or focus loss,
and a parameter field holds its draft under the edit protocol.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let tag = ui.signal(String::from("draft"));
let field = ui.mount_tree(Element::new("tag",
    TextField::new(tag.clone()).normalize(|text| Ok(text.trim().to_lowercase()))))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.replace_text(&field, " Reports ")?;
assert_eq!(tag.get()?, "draft"); // a draft until Enter or focus loss
driver.key(KeyCode::Enter)?;
assert_eq!(tag.get()?, "reports");
# Ok::<(), Box<dyn std::error::Error>>(())
```

# In-place editors

An in-place editor, such as [`InlineText`], shows its text at rest and edits
it in a child it mounts under the key `"editor"`. A test begins editing on the
label, with F2 or Enter through [`Driver::key`](crate::testing::Driver::key),
a double click, or [`TextCommand::BeginEdit`]. Focus then moves to the child
and typed text goes there: the child's semantic value is the draft, while the
label's stays the saved text until Enter or focus loss saves the draft. The
label is not itself an editor, so
[`Driver::replace_text`](crate::testing::Driver::replace_text) takes the
child, and on the label reports
[`TestError::NotAnEditor`](crate::testing::TestError::NotAnEditor).

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let name = ui.signal(String::from("Draft"));
let label = ui.mount_tree(Element::new("name", InlineText::new(name.clone())))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.runtime_mut().focus(&label)?;
driver.key(KeyCode::F2)?; // begins editing with the text selected
let editor = driver.find(&label, &["editor"])?;
assert_eq!(driver.runtime().focused(), Some(editor.clone()));
driver.type_text("Final")?;
assert_eq!(driver.semantics(&editor)?.value, Some(SemanticValue::Text("Final".into())));
assert_eq!(driver.semantics(&label)?.value, Some(SemanticValue::Text("Draft".into())));
assert!(matches!(driver.replace_text(&label, "Other"), Err(TestError::NotAnEditor { .. })));
driver.replace_text(&editor, "Done")?;
driver.key(KeyCode::Enter)?; // saves the draft; focus returns to the label
assert_eq!(name.get()?, "Done");
assert_eq!(driver.runtime().focused(), Some(label));
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Keys and chords

[`Driver::key`](crate::testing::Driver::key) presses and releases one named key,
and [`Driver::chord`](crate::testing::Driver::chord) a [`KeyChord`] with the
physical key that produces it, which a character chord does not name. Both go
through [`Runtime::command_key_input`], so application commands see them as a
user's keys. They are synthetic: no text, no composition, and a chord's
modifiers are pressed in a fixed order, Control, Alt, Shift, then Super, each
as its physical key with the modifiers held reported through
[`Runtime::native_modifiers`]. A test of a layout, of text a key carries, of a
dead key or an input method builds a [`CommandKeyInput`] itself, and a test of
one component's own key handling uses [`Runtime::key_input`].

A modifier held across other input, such as Control held while the wheel
zooms, is pressed with `command_key_input` and reported with
`native_modifiers`, as the native host reports it; after a chord, physical
modifier keys alone no longer change the reported modifiers.

The driver's keys need neutral input: a key held or a modifier reported through
the low-level methods is
[`TestError::InputHeld`](crate::testing::TestError::InputHeld), so the driver
never releases a press it did not make. Whatever fails, it releases every key it
pressed.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let undone = ui.signal(0);
let counter = undone.clone();
ui.register_command("Undo", CommandScope::Application, vec![KeyChord::primary('z')],
    move |_, _| counter.update(|n| *n += 1))?;
let mut driver = Driver::new(&mut ui);
driver.chord(KeyChord::primary('z'), KeyCode::KeyZ)?;
assert_eq!(undone.get()?, 1);
assert!(driver.runtime().keyboard().pressed().next().is_none());
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Nothing focused

[`Driver::clear_focus`](crate::testing::Driver::clear_focus) is the selected
window's deactivation, as when the user switches to another application,
followed by a settle. It ends what the window's focus held: pressed keys and
reported modifiers, menus and popovers (modal dialogs stay), and the focused
editor's edit, which applies its focus-loss rules, so a valid draft is saved
as the [draft policy](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/text-drafts.md#draft-policy)
says. Releasing held keys is what a deactivation does, so it needs no neutral
input, and the next action needs no release first. Application commands still
receive chords with nothing focused.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let tag = ui.signal(String::new());
let field = ui.mount_tree(Element::new("tag",
    TextField::new(tag.clone()).normalize(|text| Ok(text.trim().to_owned()))))?;
let saves = ui.signal(0);
let counter = saves.clone();
ui.register_command("Save", CommandScope::Application, vec![KeyChord::primary('s')],
    move |_, _| counter.update(|n| *n += 1))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.runtime_mut().focus(&field)?;
driver.type_text(" urgent ")?;
assert_eq!(tag.get()?, ""); // a draft until Enter or focus loss
driver.clear_focus()?;
assert_eq!(tag.get()?, "urgent");
assert_eq!(driver.runtime().focused(), None);
driver.chord(KeyChord::primary('s'), KeyCode::KeyS)?;
assert_eq!(saves.get()?, 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Settling

Input is delivered to its component at once: a plain editor's binding is
written when `type_text` returns. The tree, derived bindings, dynamic children
and layout show the result after the next flush, which is why every driver
action ends with [`Driver::settle`](crate::testing::Driver::settle), one
[`Runtime::flush`] 16 ms after the runtime's clock. One flush settles updates,
layout, focus and hover feedback and the notifications the input requested; it
does not wait for work deferred to a later flush, background results or timers
due later. [`Driver::advance`](crate::testing::Driver::advance) moves the clock
by more in one jump, and missed deadlines produce one update, so a test of
something counted in frames, such as a debounce, calls `settle` in a loop.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let text = ui.signal(String::new());
let length = text.map(|text| text.len())?;
let field = ui.mount_tree(Element::new("text", TextField::new(text.clone())))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.runtime_mut().focus(&field)?;
driver.runtime_mut().text_input("abc")?; // low level: no settle yet
assert_eq!(text.get()?, "abc");
driver.settle()?;
assert_eq!(length.get()?, 3);
# Ok::<(), Box<dyn std::error::Error>>(())
```

# List rows

[`Driver::address_children`](crate::testing::Driver::address_children) lists
the components one address segment below a parent, in child order, each with
the segment [`Driver::find`](crate::testing::Driver::find) takes for it. Each
row of an [`Each`] is keyed by its item's key, and its address is the `Each`
element's address followed by that key: the default container that holds the
rows is internal structure and adds no segment, so the `Each`'s address
children are its rows, in list order. [`Selector::children`] of the `Each`'s
path returns the same rows with their semantics in one query, in incarnation
order rather than list order:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
let tasks = ui.signal(vec!["write".to_owned(), "ship".to_owned()]);
let root = ui.mount_tree(
    Each::new(&tasks, Clone::clone, |_, task| Label::new(task.as_str())).key("tasks"),
)?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
tasks.set(vec!["ship".to_owned(), "write".to_owned()])?;
driver.settle()?;
let rows = driver.address_children(&root)?;
let segments: Vec<&str> = rows.iter().map(|row| row.segment.as_str()).collect();
assert_eq!(segments, ["ship", "write"]);
assert_eq!(driver.semantics(&rows[0].id)?.name.as_deref(), Some("ship"));

let result = driver.runtime().query(
    &InspectionQuery::components(Selector::children(["tasks"])).detail(Detail::Semantics),
);
assert_eq!(result.components.len(), 2);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A container the application gives with `within` keeps its key in the rows'
addresses, so the `Each` has one address child, the container, and the rows
are the container's:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
let tasks = ui.signal(vec!["write".to_owned(), "ship".to_owned()]);
let root = ui.mount_tree(
    Each::new(&tasks, Clone::clone, |_, task| Label::new(task.as_str()))
        .within(|rows| Column::new(rows).key("rows"))
        .key("tasks"),
)?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let container = driver.find(&root, &["rows"])?;
assert_eq!(driver.address_children(&root)?[0].id, container);
let segments: Vec<String> = driver.address_children(&container)?
    .into_iter()
    .map(|row| row.segment)
    .collect();
assert_eq!(segments, ["write", "ship"]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A [`VirtualList`] mounts only the rows near its viewport, its overscan and the
rows it keeps mounted for focus, a pointer gesture or `keep_mounted`, and its
address children are exactly those, in index order. A row that is not mounted
is not listed: reveal it with the list's [`ListController`], settle, and it is:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

struct Numbers;
impl ListItems for Numbers {
    fn len(&self) -> usize {
        100
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < 100).then(|| format!("row-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        (index < 100).then(|| Label::new(format!("Row {index}")).into())
    }
}

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let controller = ListController::new(&ui);
let items = ui.signal(ListSource::new(Numbers));
let list = ui.mount_tree(Element::new(
    "numbers",
    VirtualList::new(items.read_only(), 20.0)?.controller(controller.clone()),
))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let mounted = |driver: &Driver<'_>| -> Result<Vec<String>, TestError> {
    Ok(driver.address_children(&list)?.into_iter().map(|row| row.segment).collect())
};
assert_eq!(mounted(&driver)?[0], "row-0");
assert!(!mounted(&driver)?.contains(&"row-80".to_owned()));
let revealed = controller.reveal("row-80")?;
driver.settle()?;
assert!(matches!(revealed.status(), ListRevealStatus::Mounted(_)));
assert!(mounted(&driver)?.contains(&"row-80".to_owned()));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A [`Table`]'s body and the component that reports edit ends are internal
structure, so the table's address children are its mounted rows, in source
order, with the same retention as a list's:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;

let items = DataSource::new(["Cable", "Mouse", "Laptop"]).table_rows(
    |name| name.to_lowercase(),
    |name, _| Some(Element::new("name", Label::new(*name))),
);

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
let state = TableController::new(
    &ui,
    ListSelection::new(&ui, SelectionMode::Single),
    [TableColumn::new("name", "Name")],
    items,
)?;
let table = ui.mount_tree(Element::new("parts", Table::new(&state, 24.0)?))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
let segments: Vec<String> = driver.address_children(&table)?
    .into_iter()
    .map(|row| row.segment)
    .collect();
assert_eq!(segments, ["cable", "mouse", "laptop"]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

[`Runtime::children`] stays the structure walk for hosts and custom
components: it lists structural wrappers too, such as an `Each`'s default
container and a table's body.

# Tables

A [`Table`] cell is a component keyed by its column, below the row, and the
content [`TableItems::cell`] returns is below the cell under its own key, so
a cell's content is at `<table>/<row key>/<column key>/<content key>`; the
table's [addresses and tests](Table#addresses-and-tests) describe them. Content
keyed like its column is allowed, since keys are unique only among siblings,
but [`Runtime::find_descendant`] below the row then sees the cell and the
content and refuses the lookup; the full address finds the content.

The column titles are the table's [semantic items](Semantics::items), and each
has the [bounds](SemanticItem::bounds) of its visible part of the header, in
window coordinates.
[`Driver::click_item`](crate::testing::Driver::click_item) clicks the middle
of one, as a pointer would, so a sortable column asks for its sort; the
keyboard route is Alt with Up or Down on the active column. The row height
comes from the theme's ControlHeight when a row holds controls, so
development validation reports nothing taller than a row:

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;
use std::rc::Rc;

#[derive(Clone)]
struct Job {
    name: &'static str,
    status: ProgressStatus,
}
fn source(jobs: Rc<Vec<Job>>) -> TableSource {
    DataSource::from_owner(jobs, |jobs| jobs.as_slice())
        .table_rows(|job| job.name.to_owned(), |job, column| {
            Some(match column {
                // Keyed like its column, which the full address tells apart.
                "name" => Label::new(job.name).key("name"),
                "progress" => Row::new([
                    ProgressBar::new(job.status).key("bar").with_grow(1),
                    Label::new(match job.status.fraction() {
                        Some(done) => format!("{:.0}%", done.get() * 100.0),
                        None => String::new(),
                    })
                    .key("percent"),
                ])
                .key("cell"),
                _ => return None,
            })
        })
}

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
let jobs = Rc::new(vec![
    Job { name: "upload", status: ProgressStatus::of(100, 100) },
    Job { name: "render", status: ProgressStatus::of(42, 100) },
]);
let controller = TableController::new(
    &ui,
    ListSelection::new(&ui, SelectionMode::Single),
    [
        TableColumn::new("name", "Job").width(Length::from(120)).sortable(true),
        TableColumn::new("progress", "Progress").width(Length::from(160)),
    ],
    source(jobs.clone()),
)?;
let theme = ui.theme();
let row_height = theme.metrics(theme.density()?)?.metric(MetricRole::ControlHeight);
let republish = controller.clone();
let table = Table::new(&controller, row_height)?.on_sort(move |_, sort| {
    let mut sorted = (*jobs).clone();
    sorted.sort_by(|a, b| sort.apply(a.name.cmp(b.name)));
    republish.set_source(source(Rc::new(sorted)))
});
let table = ui.mount_tree(Element::new("jobs", table))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;

let rows = |driver: &Driver<'_>| -> Result<Vec<String>, TestError> {
    Ok(driver.address_children(&table)?.into_iter().map(|row| row.segment).collect())
};
assert_eq!(rows(&driver)?, ["upload", "render"]);
let percent = driver.find(&table, &["render", "progress", "cell", "percent"])?;
assert_eq!(driver.semantics(&percent)?.name.as_deref(), Some("42%"));
let name = driver.find(&table, &["render", "name", "name"])?;
let row = driver.find(&table, &["render"])?;
assert_eq!(
    driver.runtime().find_descendant(&row, "name"),
    Err(RuntimeError::AmbiguousKey("name".into())),
);
assert_eq!(driver.runtime().key(&name)?, "name");

let titles = driver.semantics(&table)?.items;
assert_eq!(titles[0].name.as_deref(), Some("Job"));
let [_, _, width, _] = titles[0].bounds.ok_or("the title is in view")?;
assert_eq!(width, 120.0);
driver.click_item(&table, 0)?;
assert_eq!(rows(&driver)?, ["render", "upload"]);
#[cfg(debug_assertions)]
assert!(driver.runtime().validation_report().issues.is_empty());
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Background work

[`Driver::wait_until`](crate::testing::Driver::wait_until) flushes until a
condition holds, sleeping 1 ms of wall time between rounds, and reports
[`TestError::TimedOut`](crate::testing::TestError::TimedOut) after its timeout.
It flushes at the same clock time, so work already due and delivered results
run while future deadlines do not. Polling is the test's choice; the library's
hosts never poll.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;
use std::time::Duration;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let total = ui.signal(None::<u64>);
let target = total.clone();
let _task = ui.spawn(|| (1..=100).sum::<u64>(), move |sum| target.set(Some(sum)))?;
let mut driver = Driver::new(&mut ui);
driver.wait_until(Duration::from_secs(5), |_| Ok(total.get()?.is_some()))?;
assert_eq!(total.get()?, Some(5050));
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Nothing scheduled while idle

[`Driver::quiet_for`](crate::testing::Driver::quiet_for) checks that a window
is idle: it paints the selected window, lets an interval of runtime time pass
in 16 ms frames without painting, and returns a
[`QuietReport`](crate::testing::QuietReport) whose `is_idle()` is the usual
assertion. It paints first so that damage from before the call does not
count, and it lets time pass in frames because one jump of the whole interval
runs a periodic component once. The report's fields say what remains: the
components updated during the interval (`components_updated`), the deadline
still scheduled at its end (`next_deadline`), whether the window needs
painting (`needs_paint`), and whether the baseline could be painted at all
(`baseline_painted`, false while the runtime still had queued work to run).

The check covers the selected window and the work all windows share, such as
interval timers and background results that have arrived; another window's own
animation does not make it busy, and a test checks that window by selecting it
and calling `quiet_for` again. A background worker still computing is not
seen: its thread is outside the runtime until its result arrives, so a test of
background work waits for the result with
[`Driver::wait_until`](crate::testing::Driver::wait_until) first and then
checks that the window is quiet. Choose an interval longer than the longest period to rule
out: a spinner steps every 100 ms and a focused text field's caret blinks
every 500 ms. A later deadline, such as a toast's expiry, still shows in
`next_deadline`. A zero interval checks that nothing is scheduled now without
letting time pass.

```rust
use pert_ui::prelude::*;
use pert_ui::testing::*;
use std::time::Duration;

let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
let field = ui.mount_tree(Element::new("name", TextField::new(ui.signal(String::new()))))?;
let mut driver = Driver::new(&mut ui);
driver.settle()?;
driver.runtime_mut().focus(&field)?;
// The focused field's caret blinks.
let report = driver.quiet_for(Duration::from_secs(1))?;
assert!(!report.is_idle());
assert!(report.next_deadline.is_some());
driver.clear_focus()?;
assert!(driver.quiet_for(Duration::from_secs(1))?.is_idle());
# Ok::<(), Box<dyn std::error::Error>>(())
```

# The close policy

With the `native` feature, which `desktop` and `desktop-cpu` enable,
[`App::headless`] starts an [`App`] without an event loop or window: the
viewport is the main window's configured size, the initializer runs and the
content is laid out. [`HeadlessApp::admit_close`] runs a close request's
admission and the [`App::on_close`] policy and returns the decision. Admission
releases the focus of every window the close would discard first, so a focused
editor saves a valid draft by its own focus-loss rules before the policy reads
the application's state, and a synchronous `KeepOpen` focuses the released
editor again.

The initializer's value is the [application state][app-state]
that `on_close` and the test share: [`HeadlessApp::state`] reads it, and
[`HeadlessApp::runtime_and_state_mut`] lends the runtime and the state at once,
so the test drives the runtime with the handles the state holds. An
application's builder function returns `App<State>`, so a test starts it with
`app().headless()?`, as `main` runs it with `app().run()`.

```rust
# #[cfg(feature = "native")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::prelude::*;
    use pert_ui::testing::*;

    // What the application builds; its close policy and the test read it.
    struct Notes {
        field: WidgetId,
        text: Signal<String>,
    }
    fn app() -> App<Notes> {
        App::new("Notes", |ui| {
            let text = ui.signal(String::new());
            // A length limit makes the field hold a draft until Enter or focus loss.
            let field = ui.mount_tree(Element::new("note",
                TextField::new(text.clone()).max_length(Some(200))))?;
            Ok(Notes { field, text })
        })
        .on_close(|_, notes, _| {
            Ok(if notes.text.get()?.is_empty() {
                NativeCloseAction::Close
            } else {
                NativeCloseAction::KeepOpen
            })
        })
    }

    let fonts = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?;
    let mut app = app().fonts(fonts).headless()?;
    let (ui, notes) = app.runtime_and_state_mut();
    Driver::new(ui).replace_text(&notes.field, "Call the bank")?;
    assert_eq!(notes.text.get()?, ""); // still a draft
    let main = app.main_window();
    assert!(matches!(app.admit_close(&main)?, NativeCloseAction::KeepOpen));
    let notes = app.state();
    assert_eq!(notes.text.get()?, "Call the bank"); // saved before the policy ran
    assert_eq!(app.runtime().focused(), Some(notes.field.clone()));
    app.shutdown()?;
    Ok(())
}
# #[cfg(not(feature = "native"))]
# fn main() {}
```

`admit_close` does not apply the decision. For `Defer`, the test drives the
confirmation and reads the decision signal with [`Runtime::read_signal`]. Each
call runs the policy again.

Admission saves only what a focused editor's focus loss saves. A draft a field
keeps otherwise, such as a disabled field's typed text or a refused draft left
in a field that lost focus earlier, is not saved; a close policy that should
keep such a window open counts the unsaved fields with `on_modified` and a
[`FormFields`], as [`IntegerInput::on_modified`]'s example does, and reads
[`FormSummary::modified`]. The
[settings-form recipe](crate::guide::state#a-settings-form) shows such a
policy with a Revert that discards the kept drafts.

# A capture

With the `cpu` feature, [`CpuRenderer`] renders a capture without a GPU. Declare
capture support, request the capture, flush and let the renderer serve the
pending jobs; the [diagnostics chapter](crate::guide::diagnostics) describes the
capture targets. The renderer answers the request on the test's own thread, so
the test takes the reply with [`Pending::try_reply`] once it has served it:
[`Pending::wait`] there would block forever on a reply that has not arrived.
[`FrameImage::encode_png`] encodes the image for a file. Cargo gives an
integration test a scratch directory in the compile-time variable
`CARGO_TARGET_TMPDIR`; a doctest has none, so this example falls back to the
system's temporary directory.

```rust
# #[cfg(feature = "cpu")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::prelude::*;
    use pert_ui::testing::*;

    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    ui.mount_tree(Element::new("title", Label::new("Hello")))?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    driver.runtime().set_capture_support(true);
    let pending = driver.runtime().request_capture(CaptureRequest::new(
        CaptureTarget::window(&driver.runtime().primary_window()),
    ));
    driver.settle()?;
    // Not served yet: the flush only queued the job, and `wait` would block forever.
    assert!(matches!(pending.try_reply(), Err(WaitError::Timeout)));
    CpuRenderer::new().serve_captures(driver.runtime_mut());
    let capture = pending.try_reply()?.value?; // served above
    let image: &FrameImage = &capture.image;
    assert_eq!((image.width(), image.height()), (300, 200));

    let directory = option_env!("CARGO_TARGET_TMPDIR")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    let file = directory.join("hello.png");
    std::fs::write(&file, image.encode_png())?;
    assert!(std::fs::read(&file)?.starts_with(b"\x89PNG"));
    Ok(())
}
# #[cfg(not(feature = "cpu"))]
# fn main() {}
```
