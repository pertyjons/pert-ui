//! Standard local text editors sharing public text/input extension points.

mod conceal;
mod editing;
mod editor;
mod keys;
mod menu;
mod pointing;
mod view;

use crate::*;
use editor::Editor;
use editor::check_text;
pub(crate) use keys::{command_modifier, key_movement, text_key_outcome, unhandled_text_key};
pub(crate) use menu::{FieldMenu, place_menu};
use std::{rc::Rc, time::Duration};

mod inline;
pub(crate) use inline::{InlineField, text_pointer};
mod draft;
pub use draft::{DraftAlign, DraftEditor, DraftEditorController, DraftSelection};
mod inline_text;
mod spaced_paste;
pub use inline_text::InlineText;
mod modified;
mod normalize;
pub use normalize::InputRejection;
mod search;
pub use search::{SearchField, SearchKey};
mod number_inputs;
pub use number_inputs::{DecimalInput, InlineDecimal, InlineInteger, IntegerInput};

const BLINK: Duration = Duration::from_millis(500);
type Submit = Box<dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>>;
type ModifiedReport = Box<dyn FnMut(&mut EventContext, bool) -> Result<(), RuntimeError>>;
/// Which application callback a requested delivery reports to.
#[derive(Clone, Copy)]
enum Report {
    Modified,
    Refusal,
    /// Applies the editor session's pending start.
    Start,
}
type RefusalReport =
    Box<dyn FnMut(&mut EventContext, Option<&TextEditError>) -> Result<(), RuntimeError>>;

/// A single-line editor bound to a UI-local `Signal<String>`.
///
/// Defaults to body typography and a 240-pixel preferred width. Changes immediately
/// update the binding, unless [normalization or length limits](#normalization)
/// or a [session](Self::session) enable draft mode;
/// Enter invokes an optional submit callback once per press.
/// Text is vertically centered in the field's available height.
/// Focusing the field leaves its caret and selection where its last edit or
/// movement left them, which is the start of the text before the first edit
/// and after an external write, so [`Runtime::focus`](crate::Runtime::focus)
/// followed by typing inserts there; a pointer press places the caret where it
/// lands, and [`TextCommand::SelectAll`] selects the whole text for
/// replacement.
/// Escape/focus loss discard only uncommitted IME text. External writes win, reset
/// selection and clear local undo. This is not an authoritative parameter gesture.
///
/// Both editors support arrows, Home/End, Shift selection, platform Ctrl/Cmd+A/C/X/V/Z,
/// redo with Shift+Ctrl/Cmd+Z (also Ctrl+Y outside macOS), word navigation/deletion,
/// pointer drag selection, double-click word selection and triple-click select-all.
/// Repeated editing keys are accepted; Tab/Shift+Tab traverse focus. Consecutive
/// clicks must be within 500 ms and four logical pixels of the previous one, as
/// [`ClickCounter`](crate::ClickCounter) counts them; a fourth click starts over.
/// Local undo keeps 32 edits.
///
/// Bound strings must be at most [`TextEditError::MAX_TEXT_BYTES`] bytes of UTF-8 and contain no control characters
/// or line separators; [`Self::check`] tells whether a string meets these
/// rules. Typed
/// text with a control character the field does not accept is rejected with
/// [`RuntimeError::TextEdit`]. An edit that would take the text past
/// [`TextEditError::MAX_TEXT_BYTES`] (typing, an IME commit or a paste into a full field) is
/// refused without an error, as any editor at its limit refuses input: the text,
/// selection and binding stay unchanged, and a composition that would not fit
/// is not shown until one that fits or the commit arrives.
/// Pasted line breaks (CR, LF, NEL, vertical tab, form feed and the Unicode line
/// and paragraph separators) and tabs become spaces, and other pasted control
/// characters are dropped.
///
/// The whole text is prepared as one layout, so it must also fit the
/// [`TextLimit`] preparation limits at the editor's width and the effective
/// scale: a single-line field's text may be at most
/// [`TextLimit::MAX_RASTER_SIDE`] physical pixels wide and a text area's
/// wrapped lines that tall, about 400 lines of body text at scale 1 and half
/// as many at scale 2. An edit is prepared before the binding is written, and
/// one whose result would exceed such a limit is refused without an error
/// like an edit past the byte limit. For a single-line binding these limits
/// depend on the width, the scale and the fonts, which only layout knows, so
/// [`Self::check`] cannot see them and the field does not refuse such a
/// value. The next preparation of the text returns [`TextError::TooLarge`]
/// for it: [`Runtime::flush`](crate::Runtime::flush) when the editor is laid
/// out, as at mounting or after a change of width or scale, and otherwise
/// [`Runtime::paint`](crate::Runtime::paint), also when a narrower width or
/// a larger scale makes text that fitted too wide, until the value, the
/// width or the scale changes. An application that binds text of unknown
/// length keeps it well below these limits;
/// [`EventContext::text`](crate::EventContext::text) and
/// [`MeasureContext::text`](crate::MeasureContext::text) prepare a candidate
/// at a width, `None` for a single-line field, and return the same error.
///
/// A bound value that breaks the byte or character rules, written by the
/// application, is refused
/// by the field rather than failing the runtime: the field keeps showing its
/// previous text, draws the error outline, reports `binding_error` in
/// inspection and to [`TextField::on_binding_refusal`], marks its semantics
/// invalid, and accepts no edits, so it never
/// overwrites the application's value. Selection and copy still work. The next
/// acceptable binding value ends the refusal. The binding itself is never
/// rewritten; check or clean text with [`Self::check`] before writing it.
///
/// Clipboard errors propagate (an empty/non-text clipboard is a no-op), and
/// failed cut preserves the text. No clipboard is installed
/// in a headless runtime unless the host calls `HostIntegration::set_clipboard`.
///
/// Both editors own a clipboard context menu, opened with the secondary pointer
/// button at the pointer or with the ContextMenu (Menu) key or Shift+F10 below
/// the field. Right-clicking leaves the caret and selection alone, so the menu
/// acts on what the field already shows.
/// It offers Copy, Cut, Paste, Paste Before and Paste After, which are the
/// [`TextCommand`] variants; an action that does not apply to the current
/// selection, clipboard or read-only state is shown grayed out rather than hidden.
/// Availability is decided once when the menu opens, from one clipboard read, so
/// an open menu polls nothing. A consumer can build the same menu from
/// [`ContextMenu`](crate::ContextMenu), [`MenuItem::enabled`] and
/// [`EventContext::request_text_command`](crate::EventContext::request_text_command).
///
/// Caret blinking uses one 500 ms deadline while focused and editable; hidden,
/// unfocused and read-only editors do not blink. Text edits retain outer geometry.
/// An enabled field uses SurfaceHover under the pointer without changing layout.
///
/// Describing a mounted field again applies the new binding, style,
/// permissions, normalizer and callbacks. A different binding ends the edit in
/// progress as an application write does: a composition and a draft are
/// dropped unsaved and undo is cleared. The same binding keeps them.
///
/// # Keys
///
/// A focused editor claims the chords below in its editing phase, before
/// [command bindings](crate::Runtime::register_command), so a command bound to
/// one of them does not run while the editor has focus. Shift with a movement
/// extends the selection. Outside the cases below, every other chord is left
/// to the editor's ancestors and to command bindings:
///
/// - A disabled editor claims no key.
/// - While an IME composition is active, the editor claims every key, so
///   the input method's keys never reach a command.
/// - A read-only editor, or one refusing its bound value, still claims the
///   movement, selection and clipboard chords: the caret moves, the
///   selection extends and Copy writes the clipboard. It also claims Cut,
///   Paste and the undo chords, which change no text there. It leaves
///   Backspace and Delete to its ancestors and command bindings, and Enter
///   too unless a session holds it (next item).
/// - A `TextField` attached to an [`EditorSession`](crate::EditorSession)
///   claims Enter, and Tab or Shift+Tab without Control, Alt or Super, in
///   every enabled state, read-only included, and Escape outside a
///   composition or drag, so none of them reaches an ancestor or a command.
///   Claiming a key does not always report: during a composition or drag
///   the key is kept without saving, an edit already ended reports nothing
///   again, and a refused save reports while the edit stays open.
///   [`Self::session`] lists what each key does and reports.
///
/// - On every platform: Left, Right, Up, Down, Home and End move the caret,
///   with any modifiers the lists below do not give another meaning;
///   Backspace and Delete delete; Enter saves or submits, and inserts a line
///   break in a [`TextArea`]; Escape, while there is a composition, a
///   selection or a draft to end, ends it; the ContextMenu key and Shift+F10 open
///   the clipboard menu; Alt+F8 shows or hides a
///   [revealable](Self::revealable) concealed text.
/// - On macOS: Cmd+Left and Cmd+Right move to the line's ends, Cmd+Up,
///   Cmd+Down, Cmd+Home and Cmd+End to the text's ends, Option+Left and
///   Option+Right by word, Option+Backspace and Option+Delete delete a
///   word, and Cmd+Backspace and Cmd+Delete delete to the line's ends;
///   Cmd+A, Cmd+C, Cmd+X, Cmd+V, Cmd+Z and Shift+Cmd+Z select, copy,
///   cut, paste, undo and redo. A `TextField`, which has one line, leaves
///   Up and Down with Option or Control to commands.
/// - Elsewhere: Ctrl+Up, Ctrl+Down, Ctrl+Home and Ctrl+End move to the text's
///   ends, Ctrl+Left and Ctrl+Right by word, and Ctrl+Backspace and
///   Ctrl+Delete delete a word; Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Z,
///   Shift+Ctrl+Z and Ctrl+Y select, copy, cut, paste, undo and redo. A
///   `TextField`, which has one line, leaves Up and Down with Alt or Super
///   to commands; a [`TextArea`] moves by line with them.
///
/// # Normalization
///
/// Disabling retains an unsaved draft but cannot save it, including on immediate
/// focus loss; reenabling permits a later explicit save or focus-loss save.
///
/// With [`Self::normalize`], [`Self::min_length`] or [`Self::max_length`],
/// the field holds a draft instead of writing the
/// binding on every edit. Enter (a fresh press, outside IME composition) and
/// focus transfer or window focus loss save a changed draft: the normalizer
/// adjusts or refuses it, and an accepted result is written once and replaces
/// the draft. The submit callback runs after a successful Enter save and
/// receives the saved text; a refused save does not call it. Escape discards
/// the draft, after first ending a composition or collapsing a selection as it
/// always does, and hiding discards it without saving. Undo and redo act on the
/// draft and never normalize; a save clears the local undo history. An
/// external write that changes the binding wins over the draft and discards it,
/// so a later focus loss has nothing to save. Writing the value the field
/// already shows changes nothing and keeps the draft;
/// [`FormFields::discard_drafts`](crate::FormFields::discard_drafts) or
/// [`TextCommand::DiscardDraft`](crate::TextCommand::DiscardDraft) ends it.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, KeyAction, KeyCode, Runtime, TextField};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let tag = ui.signal(String::new());
/// let field = ui.mount_tree(Element::new("tag",
///     TextField::new(tag.clone()).normalize(|text| Ok(text.trim().to_lowercase()))))?;
/// ui.focus(&field)?;
/// ui.text_input("  Reports ")?;
/// assert_eq!(tag.get()?, ""); // still a draft
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// assert_eq!(tag.get()?, "reports");
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Runtime, TextField};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let name = ui.signal(String::from("Example"));
/// let field = ui.mount_tree(Element::new("name", TextField::new(name.clone())))?;
/// ui.focus(&field)?;
/// ui.text_input("New ")?;
/// assert_eq!(name.get()?, "New Example");
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
///
/// # Inspection parts
///
/// The editable value is Some(SemanticValue::Text(String::new())) when empty;
/// a protected editor deliberately omits its value. Static label text instead
/// uses a semantic name and leaves the value absent.
///
/// [`Driver::exposed_part`](crate::testing::Driver::exposed_part) finds this
/// editor's `clipboard` menu scope; query that scope's `items` for its command
/// rows. The declaration exists while closed. A context-menu request opens it;
/// finding or revealing the hidden rows does not. The menu's item rectangles
/// and pointer behavior follow [`crate::Menu`]. Protected/disabled state still
/// restricts the available clipboard actions.
#[must_use]
pub struct TextField(Editor);
description_debug!(TextField);

/// A multiline local text editor with monospace typography by default.
///
/// Uses [`TextStyle::Monospace`] (`FontRole::Monospace`), a 320-pixel preferred
/// width and six visible lines.
/// Soft wraps to its allocation and scrolls internally to reveal the caret;
/// wheel scrolls the text. Enter inserts LF, Tab traverses focus. Pasted CRLF,
/// CR, NEL, vertical tab, form feed and the Unicode line and paragraph
/// separators become LF, pasted tabs are kept and other pasted control
/// characters are dropped. Bound text accepts LF and tabs, but no other control
/// characters or line separators; text read from a file with CRLF line endings,
/// for example, must be converted before it is written to the binding.
/// Call `style` to override typography.
///
/// A tab stays U+0009 in the binding, clipboard, inspection and undo history,
/// and the caret moves over it as one grapheme. It is shown as blank space as
/// wide as the font's shaped advance for it (one character cell in fixed-width
/// monospace fonts such as Noto Sans Mono), not as an aligned tab stop, so tabs do not line up
/// columns of unequal text. A tab that a registered font ligates with
/// printable text keeps that glyph, as [`TextLayout`](crate::TextLayout)
/// describes.
///
/// Spaces and tabs that do not fit at the end of a wrapped line hang past
/// it rather than wrapping: after the line in left-to-right text and before
/// it in right-to-left text. The caret is drawn, revealed and reported to
/// input methods inside the text's box instead, which spans the wider of the
/// measured text, [`TextLayout::size`](crate::TextLayout::size), and the wrap
/// width; so does the right-to-left caret on a line's right edge. Typing or
/// holding Space at a full line does not move the text progressively farther;
/// consecutive caret stops in hanging whitespace are drawn at the same edge.
/// Outward rounding at a fractional scale can cause a bounded shift of less
/// than one physical pixel, retained for repeated whitespace and removed when
/// the next word wraps.
/// The selection keeps its offsets, and its fill and a composition underline
/// over hanging whitespace keep their own geometry, clipped by the text area.
/// Clicking the drawn caret places the caret at the text under the pointer,
/// as anywhere else, which need not be the hanging position it was drawn for.
///
/// Horizontal scrolling, by caret reveal or the wheel, stays between zero
/// and that box's width less the text area's. An unbreakable word wider than
/// the area still scrolls sideways; a wheel step with nothing left to scroll
/// is left to the enclosing view. At a fractional scale, where the
/// measured size rounds whitespace that fills the last line up past the wrap
/// width, the text can scroll by less than one physical pixel. In a text area
/// narrower than the caret, the caret's end is shown. Arrangement, such as a
/// resize, reveals the caret even while the field is unfocused; a wheel step
/// between an edit and its paint keeps the scrolled offset instead of that
/// edit's reveal.
///
/// Text taller than the field shows the same vertical scrollbar as scroll areas,
/// views and windows: a track strip along the text's right edge with a thumb in
/// `ColorRole::ScrollbarThumb`, or `ScrollbarThumbHover` while the pointer is
/// over the strip or dragging it, sized by the theme's scrollbar metrics (8, 4 and at least 12 logical
/// pixels at Standard). It appears only while
/// the text overflows and overlays the text instead of rewrapping it, so showing
/// it never reflows the lines. Primary dragging preserves the thumb grab position;
/// clicking the track centers the thumb there and starts a drag. Release ends
/// dragging, and Escape or context loss cancels it at the current offset without
/// restoring the previous one. Scrolling never moves the caret or selection, and
/// the next caret movement, edit or resize reveals the caret again. Scrolling
/// repaints without remeasuring, and the pointer keeps the ordinary arrow over the
/// bar. A read-only field keeps its bar; a disabled one shows none, because it
/// does not scroll at all. Single-line fields scroll horizontally without a
/// scrollbar, by caret reveal and the wheel alike, up to one caret width past
/// the measured text.
///
/// For large documents outside form-sized input, enable `document` on
/// `pert-ui-extras` and use `pert_ui_extras::document::Document::edit`.
///
/// Unlike a single-line field, a text area checks external writes during
/// layout. If wrapping exceeds a [`TextLimit`], [`Self::on_binding_refusal`]
/// reports [`TextEditError::PreparationLimit`]. The area shows the previous
/// accepted value if it still fits, otherwise an empty field. Editing stays
/// blocked until a replacement or a layout change makes the binding fit.
/// The application retains the entire value throughout.
///
/// Binding ownership, byte limits,
/// selection, clipboard, undo, cancellation and scheduling follow `TextField`,
/// and so do the [chords it claims](TextField#keys), except that a text area
/// also claims Up and Down with Alt or Super outside macOS, as line movement.
/// This is plain text, with no syntax highlighting or host project undo policy.
/// An enabled field uses SurfaceHover under the pointer without changing layout.
///
/// # Normalization
///
/// [`Self::normalize`] follows [`TextField`'s normalization](TextField#normalization),
/// except that Enter inserts a line break, so only focus transfer or window
/// focus loss saves the draft.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Runtime, TextArea};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let notes = ui.signal(String::from("First line\nSecond line"));
/// ui.mount_tree(Element::new("notes", TextArea::new(notes)))?;
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
///
/// # Inspection parts
///
/// The editable value is Some(SemanticValue::Text(String::new())) when empty;
/// a protected editor deliberately omits its value. Static label text instead
/// uses a semantic name and leaves the value absent.
///
/// [`Driver::exposed_part`](crate::testing::Driver::exposed_part) finds this
/// editor's `clipboard` menu scope; query that scope's `items` for its command
/// rows. The declaration exists while closed. A context-menu request opens it;
/// finding or revealing the hidden rows does not. The menu's item rectangles
/// and pointer behavior follow [`crate::Menu`]. Protected/disabled state still
/// restricts the available clipboard actions.
#[must_use]
pub struct TextArea(Editor);
description_debug!(TextArea);

macro_rules! editor_api {
    ($name:ident, $multi:expr) => {
        impl $name {
            /// Creates an enabled editor. The binding is subscribed on the first
            /// update; a foreign-runtime binding fails that update, and a value
            /// the editor does not accept is refused as described above.
            pub fn new(value: impl Into<Signal<String>>) -> Self {
                let value: Signal<String> = value.into();
                Self(Editor::new(Some(value), $multi))
            }
            /// Checks whether `text` meets the byte and character rules of
            /// this editor's bound value, so an application can reject or
            /// convert text, such as a document read from a file, before
            /// writing it to the binding. This performs no text preparation
            /// and needs no runtime, so it cannot tell whether the text fits
            /// the [`TextLimit`] preparation limits at the editor's width and
            /// scale; the type's documentation describes those.
            ///
            /// # Errors
            /// Returns [`TextEditError::TooLarge`] above [`TextEditError::MAX_TEXT_BYTES`] bytes
            /// and [`TextEditError::InvalidText`] for a control character or a
            /// Unicode line or paragraph separator that the editor does not accept.
            pub fn check(text: &str) -> Result<(), TextEditError> {
                check_text(text, $multi)
            }
            /// Overrides the default typography using a bundled semantic style.
            pub fn style(mut self, style: TextStyle) -> Self {
                self.0.style = style;
                self
            }
            /// Allows selection/copy but prevents editing and native IME activation.
            /// Equivalent to `editable(false)`; a later permission cannot lift it.
            pub fn read_only(self) -> Self {
                self.editable(false)
            }
            /// Restricts editing with a fixed or reactive permission; editable by
            /// default. Repeated calls combine restrictions; every condition must
            /// allow, and same-key redescription replaces the permission with the
            /// new description's.
            ///
            /// While editing is denied the editor keeps focus, scrolling,
            /// selection and copying but refuses edits and native IME activation.
            /// Revoking it, observed at the next update, cancels a composition and
            /// a selection drag; an unsaved draft stays but is not saved, also not
            /// on focus loss, until editing is allowed again, which replays nothing.
            /// A binding from another runtime fails the update with
            /// [`RuntimeError::ForeignRuntime`].
            pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
                self.0.restrict_editing(permission.into());
                self
            }
            /// Prevents interaction and automatic focus; still follows its binding.
            /// Equivalent to `enabled(false)`; a later permission cannot lift it.
            pub fn disabled(self) -> Self {
                self.enabled(false)
            }
            /// Restricts focus and input with a fixed or reactive permission;
            /// enabled by default. Repeated calls combine restrictions; every
            /// condition must allow, and same-key redescription replaces the
            /// permission with the new description's. A disabled editor still
            /// follows its binding.
            ///
            /// Revoking it, observed at the next update, makes the editor
            /// unfocusable and releases focus, cancels a composition and a
            /// selection drag, and keeps an unsaved draft without saving it,
            /// including on the focus loss the revocation causes. Enabling it
            /// again makes the draft editable and replays nothing. A binding from
            /// another runtime fails the update with
            /// [`RuntimeError::ForeignRuntime`].
            pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
                self.0.restrict_enablement(permission.into());
                self
            }
            /// Adjusts the entered text when it is saved, such as trimming it or
            /// changing its case, or refuses it with an [`InputRejection`].
            ///
            /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input), at the save it checks.
            ///
            /// A normalizing editor holds a **draft**: edits stay local, and the
            /// binding is written only by a save of a changed draft, which runs
            /// the normalizer, checks the result as bound text ([`Self::check`]),
            /// prepares it and writes it. See [`Self#normalization`] for when
            /// saves happen. A refused draft writes nothing and stays for
            /// correction with the error outline; the refusal ends when the
            /// draft changes. Text the application writes to the binding is
            /// never normalized, and it wins over a draft. Without a normalizer
            /// the editor writes the binding on every edit, as by default.
            ///
            /// The function must be deterministic, bounded and free of side
            /// effects, binding writes and I/O, and idempotent: normalizing its
            /// own output must return that output unchanged, so a saved value
            /// stays as it is on the next save. It never sees IME preedit, only
            /// committed text. Installing another normalizer replaces this one.
            pub fn normalize(
                mut self,
                normalize: impl Fn(String) -> Result<String, InputRejection> + 'static,
            ) -> Self {
                self.0.normalizer = Some(Rc::new(normalize));
                self
            }
            /// Tells the application about the normalizer's refusals, so it
            /// can present them, for example by publishing a
            /// [`FieldStatus`](crate::FieldStatus) through its
            /// [`FieldHandle`](crate::FieldHandle).
            ///
            /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
            ///
            /// The callback runs on the UI thread in the event phase. It
            /// receives `Some` on each save the normalizer or a length limit
            /// ([`Self::min_length`], [`Self::max_length`]) refuses, also in an
            /// editor with limits and no normalizer, and on Enter in a required
            /// field whose unchanged text is below its minimum, including
            /// a repeated refusal of the same draft, and `None` once when a
            /// reported refusal ends: at a later save that succeeds or finds
            /// nothing to save (including focus loss), at Escape, and at
            /// [`TextCommand::DiscardDraft`](crate::TextCommand::DiscardDraft),
            /// which [`FormFields::discard_drafts`](crate::FormFields::discard_drafts)
            /// sends to every field of a form. An
            /// application write or hiding that discards the draft happens
            /// outside an event, so the next save or Escape reports its end;
            /// that Escape still reaches the field's owner. Removal and
            /// shutdown report nothing: an owner that removes a field clears
            /// whatever status it published for it. Only [`InputRejection`]s
            /// are reported, not the field's own text checks.
            ///
            /// An error from the callback propagates from the input call that
            /// saved. The field has already applied the outcome by then: a
            /// refused draft is kept and marked, and a saved one is written. A
            /// failed `None` stays pending and is reported again at the next
            /// save or Escape. Replaces an earlier callback.
            ///
            /// ```
            /// # use pert_ui_widgets as pert_ui;
            /// use pert_ui::{
            ///     Element, Field, FieldStatus, FormFields, InputRejection, KeyAction, KeyCode,
            ///     Runtime, TextField,
            /// };
            /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
            /// let form = FormFields::new(&ui);
            /// let handle = form.field("name")?;
            /// let status = handle.clone();
            /// let name = ui.signal(String::new());
            /// let field = TextField::new(name.clone())
            ///     .normalize(|text| {
            ///         let text = text.trim().to_owned();
            ///         if text.is_empty() { Err(InputRejection::new("Enter a name")) } else { Ok(text) }
            ///     })
            ///     .on_rejection(move |_, rejection| {
            ///         let next = rejection.map_or(FieldStatus::Normal, |r| FieldStatus::error(r.message()));
            ///         status.set(next)
            ///     });
            /// let root = ui.mount_tree(Element::new("name",
            ///     Field::new(Element::new("input", field)).label("Name").form(&handle)))?;
            /// let input = ui.find_descendant(&root, "input")?.expect("the field's control");
            /// ui.focus(&input)?;
            /// let enter = |ui: &mut Runtime| -> Result<(), pert_ui::RuntimeError> {
            ///     ui.key_input(KeyCode::Enter, KeyAction::Press)?;
            ///     ui.key_input(KeyCode::Enter, KeyAction::Release).map(|_| ())
            /// };
            /// ui.text_input("  ")?;
            /// enter(&mut ui)?;
            /// assert_eq!(handle.status().get()?, FieldStatus::error("Enter a name"));
            /// ui.text_input("Ada")?;
            /// enter(&mut ui)?;
            /// assert_eq!(handle.status().get()?, FieldStatus::Normal);
            /// assert_eq!(name.get()?, "Ada");
            /// # Ok::<(), Box<dyn std::error::Error>>(())
            /// ```
            pub fn on_rejection(
                mut self,
                report: impl FnMut(
                    &mut EventContext,
                    Option<&InputRejection>,
                ) -> Result<(), RuntimeError>
                + 'static,
            ) -> Self {
                self.0.report.set(Box::new(report));
                self
            }
            /// Tells the application about each save that wrote the binding,
            /// with the saved (normalized) text, so it can act on a value the
            /// user finished entering, for example to update other state from
            /// it.
            ///
            /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
            ///
            /// Only an editor in draft mode saves, one with a normalizer, a
            /// length limit or, for a `TextField`, a
            /// [session](TextField::session): see [`Self::normalize`] for when. The callback runs on the UI thread in the event phase,
            /// after the binding holds the saved text, once per save that wrote
            /// it, whether Enter or focus loss saved it. It does not run for a
            /// refused draft, a draft that normalizes to the bound text (which
            /// writes nothing), Escape, application writes, hiding or removal.
            /// Without a normalizer or a length limit the editor writes the
            /// binding on every edit and never calls it; observe the binding
            /// instead. To save finished edits without adjusting or limiting
            /// the text, for example to record each one as one undo step,
            /// install the identity normalizer: `.normalize(Ok)`. A
            /// `TextField` then saves on Enter and on focus loss; in a
            /// `TextArea` Enter inserts a line break, so it saves on focus
            /// loss.
            ///
            /// The callback may write bindings. Its error propagates from the
            /// input call that saved; the text has been written by then. A
            /// failing [`Self::on_rejection`] report does not suppress it:
            /// both run, and the report's error is returned first.
            /// Replaces an earlier callback.
            pub fn on_save(
                mut self,
                saved: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
            ) -> Self {
                self.0.saved.set(Box::new(saved));
                self
            }
            /// Sets muted hint text shown while the editor is empty and nothing
            /// is being composed, such as "Name of the project". It is
            /// presentation only: never part of the value, of the semantic
            /// value or of inspection's `text`; inspection reports it as
            /// `placeholder`. Empty, the default, shows none.
            ///
            /// The hint is a [`TextSource`]: fixed plain or rich text, a
            /// binding the editor follows, or a [`StringRole`](crate::StringRole)
            /// that follows the installed string table. A binding or role is
            /// read in the editor's update; describing the editor again with
            /// the same source keeps the text already read.
            pub fn placeholder(mut self, text: impl Into<TextSource>) -> Self {
                self.0.placeholder = Caption::new(text);
                self
            }
            /// Marks the value as required by the application. Semantics
            /// report it ([`Semantics::required`]) and inspection reports
            /// `required`. It decides nothing by itself: an empty required
            /// editor is not an error unless the application publishes one,
            /// except that [`Self::min_length`] then applies to the empty
            /// value too. Wrap the editor in a [`Field`](crate::Field) with
            /// [`Field::required`](crate::Field::required) to show the marker
            /// beside the label. Default: not required.
            pub fn required(mut self, required: bool) -> Self {
                self.0.required = required;
                self
            }
            /// Sets a minimum length in grapheme clusters (user-perceived
            /// characters, not bytes or `char`s): refuses a saved value with
            /// fewer than `graphemes` of them, with an [`InputRejection`] that
            /// uses [`StringRole::AtLeastCharacters`](crate::StringRole::AtLeastCharacters)
            /// from the installed string table (English default:
            /// "Character count must be at least `count`").
            ///
            /// A length limit puts the editor in draft mode, as
            /// [`Self::normalize`] does: edits stay local and a save checks the
            /// limits after normalizing, then writes. An empty value passes
            /// unless the editor is [required](Self::required), so an optional
            /// field may stay empty. Typing is never stopped at a limit; the
            /// check happens when the draft is saved. Text the application
            /// writes is not checked. `None`, the default, sets no minimum.
            pub fn min_length(mut self, graphemes: Option<usize>) -> Self {
                self.0.min_length = graphemes;
                self
            }
            /// Sets a maximum length in grapheme clusters, as
            /// [`Self::min_length`] counts them: refuses a saved value with more
            /// than `graphemes` of them, with an [`InputRejection`] from
            /// [`StringRole::AtMostCharacters`](crate::StringRole::AtMostCharacters)
            /// in the installed string table (English default:
            /// "Character count must be at most `count`"). Draft mode and checking follow
            /// [`Self::min_length`]; typing past the limit is allowed and the
            /// [counter](Self::counter) shows it in the Error role. `None`, the
            /// default, sets no maximum.
            pub fn max_length(mut self, graphemes: Option<usize>) -> Self {
                self.0.max_length = graphemes;
                self
            }
            /// Shows the draft's grapheme count against its limit inside the
            /// field, in caption text: "12/50" against the maximum, or against
            /// the minimum when there is no maximum. The count is Muted, or in
            /// the Error role for a nonempty draft outside the limits. An empty
            /// draft stays Muted even when required. Without a limit it shows
            /// the count alone. Space is reserved for the longest count a draft
            /// can reach, with the font's widest digit in every place, so typing
            /// never reflows the field. A font whose kerning or ink makes mixed
            /// digits wider than that may use the empty space before the
            /// counter; what passes it, or does not fit a narrow field, is
            /// clipped. Default: off.
            pub fn counter(mut self, shown: bool) -> Self {
                self.0.counter = shown;
                self
            }
            /// Paints a small mark in the field's top end corner, in the
            /// Primary role, while an unsaved draft differs from the saved
            /// value. Only an editor in draft mode (with a
            /// [normalizer](Self::normalize), a length limit or, for a
            /// `TextField`, a [session](TextField::session)) holds such a
            /// draft; otherwise every edit is written at once and nothing is
            /// ever unsaved. Inspection reports the state as `dirty` and the
            /// semantics describe an unsaved draft with the installed
            /// [`UiStrings`](crate::UiStrings)'
            /// [`StringRole::TextModified`](crate::StringRole::TextModified),
            /// with or without the mark. Default: no mark.
            pub fn modified_indicator(mut self, shown: bool) -> Self {
                self.0.modified_indicator = shown;
                self
            }
            /// Calls `modified` in the event phase with `true` when the draft
            /// starts to differ from the saved value and `false` when it stops:
            /// after a save, Escape, an application write that discards the
            /// draft, or an edit back to the saved text. Changes made in an
            /// update, such as an application write, are delivered later in
            /// the same flush; each change is delivered once and in order. The
            /// callback may write signals, for example
            /// [`FieldHandle::set_modified`](crate::FieldHandle::set_modified)
            /// so a [`FormFields`](crate::FormFields) counts unsaved fields.
            /// Only an editor in draft mode ever reports `true`; it keeps a
            /// draft unsaved while disabled or read-only, which this reports,
            /// as the [draft policy](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/text-drafts.md#draft-policy)
            /// states. Its error is returned from the flush or input call
            /// that delivered it and is not replayed; a removed field reports
            /// nothing. With a [session](TextField::session) the report of a
            /// completion is requested before the session's, so a host that
            /// ends the edit and removes the field does so after the field's
            /// `false`. Replaced by a later call and by each description.
            ///
            /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
            ///
            /// ```
            /// # use pert_ui_widgets as pert_ui;
            /// use pert_ui::prelude::*;
            /// use pert_ui::KeyAction;
            /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
            /// let form = FormFields::new(&ui);
            /// let handle = form.field("name")?;
            /// let name = ui.signal(String::new());
            /// let report = handle.clone();
            /// let field = ui.mount_tree(Element::new("name",
            ///     TextField::new(name.clone())
            ///         .max_length(Some(20))
            ///         .on_modified(move |_, modified| report.set_modified(modified).map(|_| ()))))?;
            /// ui.flush(std::time::Duration::ZERO)?;
            /// ui.focus(&field)?;
            /// ui.text_input("Ada")?;
            /// ui.flush(std::time::Duration::ZERO)?;
            /// assert_eq!(form.summary().get()?.modified(), 1);
            /// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
            /// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
            /// assert_eq!(name.get()?, "Ada");
            /// assert_eq!(form.summary().get()?.modified(), 0);
            /// # Ok::<(), RuntimeError>(())
            /// ```
            pub fn on_modified(
                mut self,
                modified: impl FnMut(&mut EventContext, bool) -> Result<(), RuntimeError> + 'static,
            ) -> Self {
                self.0.modified.set(Box::new(modified));
                self
            }
            /// Reports when the field refuses a value the application wrote
            /// to its binding, with the reason, and with `None` when an
            /// acceptable value ends the refusal.
            ///
            /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
            ///
            /// A refused value, such as text longer than
            /// [`TextEditError::MAX_TEXT_BYTES`] or a control character the
            /// field does not accept, leaves the field showing its previous
            /// text, marked as refused and accepting no edits, as the type
            /// describes; this callback is how the application learns of it,
            /// for example to show a [`FieldStatus`](crate::FieldStatus) or
            /// shorten the text. It concerns only the application's own
            /// writes: refused typing and a normalizer's rejection, reported by
            /// [`Self::on_rejection`], never call it. A refusal that starts and
            /// ends within one flush reports nothing, and a later different
            /// reason reports again.
            ///
            /// The callback runs in an event phase after the flush that saw
            /// the change has settled, as [`Self::on_modified`] does, and may
            /// write bindings; its error is returned from the flush and does
            /// not undo the refusal. Its reports keep their order with the
            /// field's other reports, such as [`Self::on_modified`], and with
            /// other components' notifications. Describing the field again
            /// replaces the callback; a description without one stops the
            /// reports, and installing one on a field that already refuses its
            /// value reports that refusal.
            ///
            /// ```
            /// # use pert_ui_widgets as pert_ui;
            #[doc = concat!(" use pert_ui::{IntoElement, Runtime, TextEditError, ", stringify!($name), "};")]
            /// use std::time::Duration;
            /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
            /// let body = ui.signal(String::new());
            /// let problem = ui.signal(None::<TextEditError>);
            /// let report = problem.clone();
            #[doc = concat!(" let editor = ", stringify!($name), "::new(&body)")]
            ///     .on_binding_refusal(move |_, refusal| report.set(refusal.cloned()));
            /// ui.mount_tree(editor.key("body"))?;
            /// ui.flush(Duration::ZERO)?;
            /// body.set("x".repeat(TextEditError::MAX_TEXT_BYTES + 1))?;
            /// ui.flush(Duration::ZERO)?;
            /// assert_eq!(problem.get()?, Some(TextEditError::TooLarge));
            /// body.set("short".to_owned())?;
            /// ui.flush(Duration::ZERO)?;
            /// assert_eq!(problem.get()?, None);
            /// # Ok::<(), pert_ui::RuntimeError>(())
            /// ```
            pub fn on_binding_refusal(
                mut self,
                refusal: impl FnMut(
                    &mut EventContext,
                    Option<&TextEditError>,
                ) -> Result<(), RuntimeError>
                + 'static,
            ) -> Self {
                self.0.refusal = Some(Box::new(refusal));
                self
            }
        }
        impl Component for $name {
            /// Applies the new binding, style, permissions, normalizer and
            /// callbacks; a different binding ends the edit in progress
            /// unsaved, as described on the type.
            fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
                self.0.adopt(next.0)
            }
            fn focusable(&self) -> bool {
                self.0.enabled
            }
            fn conceals_input(&self) -> bool {
                self.0.concealed
            }
            fn cursor(&self, point: Point) -> Option<CursorIcon> {
                self.0.cursor(point)
            }
            fn text_input_state(&self) -> Option<TextInputState> {
                self.0.input_state()
            }
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                self.0.update(cx)
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                available: Constraints,
            ) -> Result<Size, RuntimeError> {
                self.0.measure(cx, available)
            }
            fn take_children(&mut self) -> Vec<Element> {
                self.0.menu_children()
            }
            fn child_visible(&self, key: &str) -> bool {
                key == "menu" && self.0.menu_shown()
            }
            fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
                (key == "menu").then_some(SurfaceKind::ContextMenu)
            }
            fn dismiss_surface(
                &mut self,
                _: &mut EventContext,
                _: SurfaceDismissal,
            ) -> Result<(), RuntimeError> {
                self.0.close_menu()
            }
            fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
                self.0.place_adornments(cx.measurement(), size)?;
                if $multi {
                    self.0.arrange_area(cx, size)?;
                } else {
                    self.0.arrange(cx.measurement(), size)?;
                }
                self.0.arrange_menu(cx, size)
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                self.0.paint(p)
            }
            fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
                self.0.set_hover(cx, hovered);
            }
            fn text_key_event(
                &mut self,
                cx: &mut EventContext,
                input: CommandKeyInput,
                transition: KeyTransition,
                _: &KeyboardState,
            ) -> Result<TextKeyOutcome, RuntimeError> {
                let outcome = self.0.key(cx, input.editing_event(transition));
                self.0.note_modified();
                if outcome? == InputOutcome::Handled {
                    return Ok(TextKeyOutcome::Handled);
                }
                Ok(unhandled_text_key(cx, input, transition))
            }
            fn keyboard_event(
                &mut self,
                cx: &mut EventContext,
                e: KeyEvent,
                keys: &KeyboardState,
            ) -> Result<InputOutcome, RuntimeError> {
                let outcome = self.0.key(
                    cx,
                    KeyEvent {
                        code: keys.control_key(e),
                        ..e
                    },
                );
                self.0.note_modified();
                outcome
            }
            fn text_command(
                &mut self,
                cx: &mut EventContext,
                command: TextCommand,
            ) -> Result<TextCommandOutcome, RuntimeError> {
                let outcome = self.0.command(cx, command);
                self.0.note_modified();
                outcome
            }
            fn text_input(
                &mut self,
                cx: &mut EventContext,
                text: &str,
            ) -> Result<(), RuntimeError> {
                let outcome = self.0.insert(cx, text).map(|_| ());
                self.0.note_modified();
                outcome
            }
            fn text_preedit(
                &mut self,
                cx: &mut EventContext,
                text: &TextPreedit,
            ) -> Result<(), RuntimeError> {
                self.0.compose(cx, text)
            }
            fn pointer_input(
                &mut self,
                cx: &mut EventContext,
                e: PointerEvent,
            ) -> Result<InputOutcome, RuntimeError> {
                let outcome = self.0.pointer(cx, e);
                self.0.note_modified();
                outcome
            }
            fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
                self.0.deliver_report(cx)
            }
            fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
                // Release local input first, as the default does, so an
                // uncommitted composition is dropped rather than saved. Only a
                // normalizing editor then holds a draft to save.
                self.0.reset();
                // Revealed concealed text is hidden again when focus leaves.
                self.0.set_revealed(cx, false)?;
                cx.invalidate(Invalidation::Paint);
                let outcome = if self.0.session.is_some() {
                    self.0.complete(cx, EditorTrigger::FocusLeft).map(|_| ())
                } else {
                    self.0.save(cx).map(|_| ())
                };
                self.0.note_modified();
                outcome
            }
            fn tab_navigation(
                &mut self,
                cx: &mut EventContext,
                direction: crate::FocusDirection,
                transition: crate::KeyTransition,
            ) -> Result<InputOutcome, RuntimeError> {
                let outcome = self.0.session_tab(cx, direction, transition);
                self.0.note_modified();
                outcome
            }
            fn visibility_changed(&mut self, visible: bool) {
                if !visible {
                    self.0.discard();
                    self.0.conceal_now();
                    self.0.note_modified();
                }
            }
            fn cancel_input(&mut self, cx: &mut EventContext) {
                // Any loss of the input context, including a modal taking
                // focus without `focus_lost`, hides revealed concealed text.
                self.input_reset_keeping_layout(cx);
                cx.invalidate(Invalidation::Paint);
            }
            fn input_reset(&mut self) {
                self.0.reset();
                self.0.conceal_now();
            }
            fn inspect(&self) -> ComponentDetails {
                self.0.inspect()
            }
        }
        impl $name {
            /// Releases local input and conceals revealed text, keeping the
            /// caret where layout allows.
            fn input_reset_keeping_layout(&mut self, cx: &mut EventContext) {
                self.0.reset();
                if self.0.set_revealed(cx, false).is_err() {
                    self.0.conceal_now();
                }
            }
        }
    };
}
editor_api!(TextField, false);
editor_api!(TextArea, true);
impl TextField {
    /// Makes this field the editor of a host's [`EditorSession`], such as a
    /// table cell's: it attaches to the edit open now
    /// ([`EditorSession::attach`]), so the host calls
    /// [`EditorSession::begin`] first.
    ///
    /// With a session the field is in draft mode whether or not it has a
    /// normalizer or limits, applies the edit's [`EditorStart`] from its next
    /// delivery once the host has focused it, and keeps Enter, Tab and
    /// Escape, reporting each once:
    ///
    /// - Enter and an unmodified Tab or Shift+Tab save as Enter does
    ///   (normalizer, length limits, required minimum, `on_save`) and report
    ///   [`EditorOutcome::Saved`], [`EditorOutcome::Unchanged`] (nothing to
    ///   write, a normalized text equal to the value, or an application write
    ///   that replaced the draft) or [`EditorOutcome::Refused`] (the draft
    ///   stays for correction, as does focus). A read-only field with a
    ///   changed draft reports `Refused`.
    /// - Escape discards the draft in one press and reports
    ///   [`EditorOutcome::Cancelled`]; no surface or ancestor sees it.
    /// - While a composition or a selection drag is active Enter and Tab are
    ///   kept without saving, Escape ends the composition or drag only, and
    ///   nothing is reported.
    /// - Focus leaving by other means saves as focus loss does and reports
    ///   [`EditorTrigger::FocusLeft`] with the outcome, unless an earlier
    ///   report already ended the edit. A hidden native window clears focus
    ///   too, and its report is delivered once the window is shown again,
    ///   as hidden windows hold notifications. Hiding and removal of the
    ///   field itself report nothing, and so does disabling it: revoking
    ///   [`Self::enabled`] releases focus as cancelled input, which keeps the
    ///   draft unsaved and the edit open for the host to end. A focus loss
    ///   that reaches a field a description disabled, before the next flush
    ///   applies it, reports nothing either.
    /// - [`TextCommand::DiscardDraft`] discards the draft without a report;
    ///   the edit stays open and its next completion reports `Unchanged`.
    ///
    /// The report comes before `on_save` runs; see [`EditorSession`] for
    /// delivery. Replaces an earlier session. Ordinary bubbling, traversal
    /// and command bindings see none of these keys while a session is set.
    pub fn session(mut self, session: &EditorSession) -> Self {
        self.0.session = Some(session.attach());
        self
    }
    /// Conceals the text, as for a password: each grapheme cluster is shown as
    /// one dot, and the field closes every way the content could leak.
    ///
    /// - The caret and selection move over the dots, so glyph widths reveal
    ///   nothing; a double click selects everything rather than a word, and a
    ///   word deletion (Ctrl+Backspace, Option+Backspace on macOS) removes
    ///   everything before or after the caret.
    /// - Copy and Cut are unavailable, by shortcut, context menu and
    ///   [`TextCommand`]; Paste Before and Paste After too. Paste still
    ///   works. The field offers no drag out of its text.
    /// - The field asks for no IME composition, so no candidate window shows
    ///   the text; typed key text arrives as committed text.
    /// - Inspection reports no `text` and no `selection`, only `length` (the
    ///   grapheme count) and `concealed`; semantics are
    ///   [protected](Semantics::protected) with no value; event history
    ///   records none of the keys typed into it
    ///   ([`Component::conceals_input`]).
    ///
    /// The binding holds the real text. Default: not concealed. Turning
    /// concealment on or off on a mounted field moves the caret to the start.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Runtime, TextField};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let password = ui.signal(String::new());
    /// let field = ui.mount_tree(Element::new("password",
    ///     TextField::new(password.clone()).concealed(true).revealable(true)))?;
    /// ui.focus(&field)?;
    /// ui.text_input("hunter2")?;
    /// assert_eq!(password.get()?, "hunter2");
    /// let details = ui.inspect().components.into_iter()
    ///     .find(|c| c.key == "password").unwrap().details;
    /// assert!(details.semantics.unwrap().protected);
    /// assert!(!details.properties.contains_key("text"));
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn concealed(mut self, concealed: bool) -> Self {
        self.0.concealed = concealed;
        self
    }
    /// Adds a reveal button (an eye icon) at the end of a
    /// [concealed](Self::concealed) field that shows the text in the clear
    /// while it is on. It belongs to the field's single Tab stop: click it, or
    /// press Alt+F8 in the focused field (as in Windows password boxes), to
    /// toggle. The text is concealed again when the field loses focus, is
    /// hidden or is removed, and when the button is withdrawn by a new
    /// description. While revealed, copying, composition and inspection stay
    /// as for concealed text. Inspection reports `revealed`. Default: no
    /// button; it has no effect on a field that is not concealed.
    pub fn revealable(mut self, revealable: bool) -> Self {
        self.0.revealable = revealable;
        self
    }
    /// Adds a clear button (a × icon) at the end of the field that empties
    /// the text, as the search field's does. It belongs to the field's single
    /// Tab stop and acts on a primary press. It shows only while the field
    /// has text and is editable (never read-only or disabled, and not during
    /// a composition), but its slot is always reserved so the text never
    /// reflows. Clearing is one undoable edit through the same path as
    /// typing: written at once without draft mode, and kept as a draft until
    /// it is saved in draft mode. It works on a [concealed](Self::concealed)
    /// field too. From the keyboard, select all and delete. Inspection
    /// reports `clear_shown`. Default: no button.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Runtime, TextField};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let query = ui.signal("draft".to_owned());
    /// ui.mount_tree(Element::new("name", TextField::new(query.clone()).clearable(true)))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let details = ui.inspect().components.into_iter()
    ///     .find(|c| c.key == "name").unwrap().details;
    /// assert_eq!(details.properties["clear_shown"], pert_ui::InspectValue::Bool(true));
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.0.clearable = clearable;
        self
    }
    /// Shows an icon before the text, Muted and at `IconSize`, such as a
    /// person before a user name. It is presentation only: the pointer edits
    /// the text as elsewhere in the field, and the icon is not part of the
    /// value or the name. Inspection reports `leading_icon`.
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.0.leading = Some(icon.into());
        self
    }
    /// Shows Muted text after the editing area, such as a unit or a domain
    /// ("ms", "@example.com"), in the field's text style. It is presentation
    /// only, never part of the value, and stays put while the text scrolls; it
    /// takes at most half of the room left for the text and is clipped beyond
    /// that. Inspection reports `suffix`. Empty, the default, shows none.
    pub fn suffix(mut self, text: impl Into<String>) -> Self {
        self.0.suffix = text.into();
        self
    }
    /// Invokes a UI-thread callback with the current committed text on a fresh
    /// Enter press. No implicit save/undo occurs; callback errors propagate.
    /// With [`Self::normalize`], Enter first saves the draft, and the callback
    /// runs only when that save succeeds, with the saved text.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_submit(
        mut self,
        submit: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.0.submit = Some(Box::new(submit));
        self
    }
}

#[cfg(test)]
mod tests;

mod clipboard_menu;
pub use clipboard_menu::TextClipboardMenu;
