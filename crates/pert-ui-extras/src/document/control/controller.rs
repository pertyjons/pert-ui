//! Application requests to a mounted document.
use super::super::DocumentRevision;
use super::*;

struct Request {
    revision: DocumentRevision,
    anchor: usize,
    focus: usize,
}
#[derive(Default)]
struct Shared {
    owner: Option<Rc<()>>,
    source: Option<DocumentSource>,
    request: Option<Request>,
}
impl Shared {
    fn owned_by(&self, owner: &Rc<()>) -> bool {
        self.owner.as_ref().is_some_and(|o| Rc::ptr_eq(o, owner))
    }
}

/// Selects and reveals ranges in a mounted [`Document`] from application
/// code, for commands such as Find Next and Go to Line. Connect it with
/// [`Document::controller`]. What to search for stays in the application.
///
/// A cloneable UI-thread handle. One controller serves one mounted document
/// at a time, including a hidden one, and may outlive it and serve a later
/// one. Sharing it between simultaneously mounted documents is unsupported.
///
/// ```
/// use pert_ui::{Element, Runtime, Viewport};
/// use pert_ui_extras::document::{Document, DocumentController, TextDocument};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(300., 100., 1.)?)?;
/// let text = ui.signal(TextDocument::new("one\ntwo\nthree")?);
/// let controller = DocumentController::new(&ui);
/// ui.mount_tree(Element::new(
///     "editor",
///     Document::edit(text.clone()).controller(&controller),
/// ))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// // Go to line 3.
/// let doc = text.get()?;
/// let start = doc.paragraph_start(2).expect("three lines");
/// assert!(controller.select(&doc.revision(), start, start)?);
/// // A result for a replaced document is refused.
/// text.set(TextDocument::new("other")?)?;
/// assert!(!controller.select(&doc.revision(), 0, 3)?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
pub struct DocumentController {
    shared: Rc<RefCell<Shared>>,
    // Wakes the document; the request itself is taken once from `shared`.
    wake: Signal<u64>,
}
impl fmt::Debug for DocumentController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentController").finish_non_exhaustive()
    }
}
impl DocumentController {
    /// Creates a controller belonging to `ui`.
    #[must_use]
    pub fn new(ui: &impl StateOwner) -> Self {
        Self {
            shared: Rc::default(),
            wake: ui.signal(0),
        }
    }
    /// Selects from `anchor` to `focus` and scrolls the selection into view.
    /// Equal offsets place the caret. The offsets are UTF-8 bytes in the
    /// document state `revision` identifies.
    ///
    /// Returns `false` without a change when no document is connected or its
    /// source now holds another revision, so a search result computed for
    /// older text cannot select something else. A document connects at its
    /// first update after mounting.
    ///
    /// An accepted request takes effect at the document's next update, or
    /// when a hidden document is shown. A newer request replaces it, and it
    /// is dropped if the document is replaced or unmounted before then.
    /// The view scrolls by the smallest distance that shows both ends. If
    /// they do not fit, `focus` is shown. A request for the current selection
    /// still scrolls.
    ///
    /// Works in views, read-only and disabled documents, moves no keyboard
    /// focus and leaves the text and undo history unchanged. It ends
    /// composition and pointer selection and closes the clipboard menu.
    /// [`Document::on_selection_change`] reports a changed selection with
    /// [`ChangeOrigin::Application`].
    ///
    /// # Errors
    /// [`TextEditError::InvalidSelection`] for an offset out of range or
    /// inside a grapheme, and the errors of [`Signal::get`] and
    /// [`Signal::set`], including for a call during update, layout or paint.
    /// An error leaves an earlier request in place.
    pub fn select(
        &self,
        revision: &DocumentRevision,
        anchor: usize,
        focus: usize,
    ) -> Result<bool, RuntimeError> {
        let doc = match &self.shared.borrow().source {
            None => return Ok(false),
            Some(DocumentSource::Fixed(doc)) => doc.clone(),
            Some(DocumentSource::Bound(signal)) => signal.get()?,
        };
        if doc.revision != *revision {
            return Ok(false);
        }
        check_boundaries(&doc, anchor, focus)?;
        self.wake.set(self.wake.get()?.wrapping_add(1))?;
        self.shared.borrow_mut().request = Some(Request {
            revision: doc.revision,
            anchor,
            focus,
        });
        Ok(true)
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.shared, &other.shared)
    }
    /// Connects `owner`. A request accepted for another owner is dropped.
    pub(super) fn attach(&self, owner: &Rc<()>, source: &DocumentSource) {
        let mut shared = self.shared.borrow_mut();
        if !shared.owned_by(owner) {
            shared.request = None;
            shared.owner = Some(owner.clone());
        }
        shared.source = Some(source.clone());
    }
    /// Disconnects `owner`, unless another document has taken over.
    pub(super) fn detach(&self, owner: &Rc<()>) {
        let mut shared = self.shared.borrow_mut();
        if shared.owned_by(owner) {
            *shared = Shared::default();
        }
    }
    /// Takes the request if it is for `doc`, and follows `source`.
    pub(super) fn receive(
        &self,
        cx: &mut UpdateContext,
        owner: &Rc<()>,
        source: &DocumentSource,
        doc: &TextDocument,
    ) -> Result<Option<(usize, usize)>, RuntimeError> {
        cx.read(&self.wake)?;
        self.attach(owner, source);
        let request = self.shared.borrow_mut().request.take();
        Ok(request
            .filter(|r| r.revision == doc.revision)
            .map(|r| (r.anchor, r.focus)))
    }
}
