//! Platform-independent IME session correlation and payload sanitization for
//! custom hosts.

use crate::{Runtime, RuntimeError, TextEditError, TextPreedit, WidgetId};
use std::ops::Range;

/// A native platform IME event routed through [`HostImeSession`].
///
/// Hosts translate their windowing toolkit's IME events into this enum so
/// session correlation, stale-event rejection and payload sanitization stay
/// backend-independent.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NativeImeEvent {
    /// The platform enabled IME composition for the active text editor.
    Enabled,
    /// The platform disabled IME composition and ended any active preedit.
    Disabled,
    /// The platform updated uncommitted composition text and its optional
    /// selected UTF-8 byte range (`start..end`, whose `end` is the caret).
    Preedit {
        /// Uncommitted UTF-8 text supplied by the platform IME.
        text: String,
        /// Optional selected UTF-8 byte range within `text`.
        cursor: Option<Range<usize>>,
    },
    /// The platform committed finished text from the IME.
    Commit(String),
}

/// Focus and session correlation for untagged native IME event streams.
///
/// Window systems deliver IME events per window rather than per widget. While a
/// focus transition or editor reset is in flight, the OS can still emit stale
/// `Preedit` or `Commit` events belonging to the previous editor or session.
/// `HostImeSession` tracks the `(WidgetId, session)` pair reported by
/// [`crate::host::HostIntegration::text_input_state`], tracks whether the
/// platform has enabled IME and is actively composing, sanitizes OS payloads
/// with [`sanitize_preedit`] and [`sanitize_commit`], and delivers them via
/// [`crate::host::HostIntegration::text_preedit_to`] and
/// [`crate::host::HostIntegration::text_input_to`].
///
/// Each `HostImeSession` tracks **one native window**. Multi-window hosts keep
/// one `HostImeSession` per native window and select that window via
/// [`crate::host::HostIntegration::select_window`] before calling
/// [`Self::reconcile`], [`Self::note`], or [`Self::receive`].
///
/// A host calls [`Self::reconcile`] after flushing/focus changes to discover
/// when to reset platform IME state, passes withheld events during backoff to
/// [`Self::note`], and delivers normal events through [`Self::receive`]. While
/// [`Self::is_composing`] is `true`, key text should remain with the IME rather
/// than also being inserted via [`Runtime::text_input`].
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::{HostImeSession, NativeImeEvent, Runtime};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let mut ime = HostImeSession::new();
/// assert!(!ime.reconcile(&ui));
/// assert!(!ime.wanted());
/// assert!(!ime.is_enabled());
/// assert!(!ime.is_composing());
/// ime.receive(&mut ui, NativeImeEvent::Disabled)?;
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct HostImeSession {
    target: Option<(WidgetId, u64)>,
    /// Retained across a clipped-caret `reconcile` (`Some` -> `None` while the
    /// same editor keeps focus) so a subsequent `Disabled` can still clear its
    /// preedit.
    cleanup_target: Option<(WidgetId, u64)>,
    enabled: bool,
    composing: bool,
}

impl HostImeSession {
    /// Creates an idle IME session with no tracked editor.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn target(runtime: &Runtime) -> Option<(WidgetId, u64)> {
        runtime
            .text_input_state()
            .map(|(id, state)| (id, state.session))
    }

    /// Synchronizes the tracked `(WidgetId, session)` with `runtime`'s
    /// currently selected window.
    ///
    /// Returns `true` when the active editor or its session changed; the host
    /// should then reset its platform IME enabled state and apply
    /// [`Self::wanted`]. When an editor stays focused but its caret scrolls out
    /// of view (`text_input_state` becomes `None`), the previous recipient is
    /// retained internally for cleanup so a following
    /// [`NativeImeEvent::Disabled`] still clears any displayed preedit.
    #[must_use]
    pub fn reconcile(&mut self, runtime: &Runtime) -> bool {
        let target = Self::target(runtime);
        if target == self.target {
            if self
                .cleanup_target
                .as_ref()
                .is_some_and(|(id, _)| runtime.focused().as_ref() != Some(id))
            {
                self.cleanup_target = None;
            }
            return false;
        }
        let previous = std::mem::replace(&mut self.target, target);
        self.cleanup_target = match (&self.target, previous) {
            (None, Some(prev)) if runtime.focused().as_ref() == Some(&prev.0) => Some(prev),
            _ => None,
        };
        self.enabled = false;
        self.composing = false;
        true
    }

    /// Whether the last reconciled runtime state has an editable widget that
    /// wants platform IME enabled.
    #[must_use]
    pub fn wanted(&self) -> bool {
        self.target.is_some()
    }

    /// Whether the platform has reported [`NativeImeEvent::Enabled`] for the
    /// tracked editor session.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether an IME composition is currently in progress for the tracked
    /// editor session.
    ///
    /// While `true`, hosts should mark key events as composing and withhold
    /// direct key-text insertion so committed text is not duplicated.
    #[must_use]
    pub fn is_composing(&self) -> bool {
        self.composing
    }

    /// Whether the runtime still composes for the tracked recipient. While its
    /// caret is clipped the runtime reports no state, but still delivers to it.
    fn current(&self, runtime: &Runtime) -> bool {
        self.target.as_ref().is_some_and(|(id, session)| {
            Self::target(runtime).map_or_else(
                || runtime.focused().as_ref() == Some(id),
                |(current, reported)| current == *id && reported == *session,
            )
        })
    }

    /// Follows the lasting IME state reported by `event` without delivering its
    /// text to `runtime`'s currently selected window.
    ///
    /// Use this for events withheld from delivery (for example while backing
    /// off after a component failure), so a one-shot platform `Enabled` or
    /// `Disabled` notification is not lost. An event belonging to a different
    /// recipient or session changes nothing: reconciling starts the new session
    /// over.
    pub fn note(&mut self, runtime: &Runtime, event: &NativeImeEvent) {
        if !self.current(runtime) {
            return;
        }
        match event {
            NativeImeEvent::Enabled => self.enabled = true,
            NativeImeEvent::Disabled => {
                self.enabled = false;
                self.composing = false;
            }
            // The IME composes whether or not its preedit can be shown, so key
            // text stays with it until it commits.
            NativeImeEvent::Preedit { text, .. } if self.enabled => {
                self.composing = !text.is_empty();
            }
            NativeImeEvent::Commit(_) if self.enabled => self.composing = false,
            _ => {}
        }
    }

    /// Flushes `runtime`'s currently selected window at its current time,
    /// updates tracked IME state, and delivers a sanitized preedit or commit
    /// to the tracked `(WidgetId, session)`.
    ///
    /// Events that arrive after the tracked session ended or after focus moved
    /// during the leading flush are safely rejected by
    /// [`crate::host::HostIntegration::text_preedit_to`] /
    /// [`crate::host::HostIntegration::text_input_to`] rather than leaking into
    /// a newly focused widget. When [`sanitize_commit`] discards an empty,
    /// control-only, or oversized commit, any active preedit is cleared so
    /// stale composition text is not left behind.
    ///
    /// # Errors
    /// Returns any [`RuntimeError`] reported by the leading flush or by
    /// delivering the event to the runtime.
    pub fn receive(
        &mut self,
        runtime: &mut Runtime,
        event: NativeImeEvent,
    ) -> Result<(), RuntimeError> {
        let flushed = runtime.flush(runtime.now());
        self.note(runtime, &event);
        flushed?;
        // Never accept a commit using the previous recipient/session, even if
        // the host has not yet reconciled platform state: the runtime compares
        // them once its own flush has settled.
        if matches!(event, NativeImeEvent::Disabled) {
            self.enabled = false;
            self.composing = false;
            let cleanup = self.cleanup_target.take();
            if let Some((id, session)) = self.target.as_ref().or(cleanup.as_ref()) {
                runtime.text_preedit_to(id, *session, &TextPreedit::empty())?;
            }
            return Ok(());
        }
        let Some((id, session)) = &self.target else {
            return Ok(());
        };
        match event {
            NativeImeEvent::Preedit { text, cursor } if self.enabled => {
                let composing = !text.is_empty();
                let preedit = sanitize_preedit(text, cursor);
                // A refused preedit belongs to a composition that has ended.
                self.composing = runtime.text_preedit_to(id, *session, &preedit)? && composing;
            }
            NativeImeEvent::Commit(text) if self.enabled => {
                self.composing = false;
                if let Some(text) = sanitize_commit(&text) {
                    runtime.text_input_to(id, *session, &text)?;
                } else {
                    runtime.text_preedit_to(id, *session, &TextPreedit::empty())?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Sanitizes OS- or browser-supplied IME preedit text into a valid
/// [`TextPreedit`].
///
/// Any malformed payload — containing control characters, Unicode line or
/// paragraph separators (`U+2028`, `U+2029`), exceeding
/// [`TextEditError::MAX_TEXT_BYTES`], or carrying an unordered or
/// non-char-boundary cursor range — returns [`TextPreedit::empty()`] so the
/// editor clears its shown composition instead of failing the component.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::{TextPreedit, sanitize_preedit};
///
/// assert_eq!(
///     sanitize_preedit("åä", Some(2..4)),
///     TextPreedit::new("åä", Some(2..4))?
/// );
/// assert_eq!(sanitize_preedit("a\u{0}b", None), TextPreedit::empty());
/// assert_eq!(sanitize_preedit("å", Some(1..2)), TextPreedit::empty());
/// # Ok::<(), pert_ui::TextEditError>(())
/// ```
pub fn sanitize_preedit(
    text: impl Into<String>,
    cursor_byte_range: Option<Range<usize>>,
) -> TextPreedit {
    let text = text.into();
    if TextEditError::check_single_line(&text).is_ok()
        && let Ok(preedit) = TextPreedit::new(text, cursor_byte_range)
    {
        return preedit;
    }
    TextPreedit::empty()
}

/// Sanitizes OS- or browser-supplied IME commit text before delivery to
/// [`crate::host::HostIntegration::text_input_to`].
///
/// Control characters are stripped, matching key-text admission. Returns `None`
/// when nothing remains or when the resulting UTF-8 byte length exceeds
/// [`TextEditError::MAX_TEXT_BYTES`], because a partial insertion would commit
/// wrong text.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::sanitize_commit;
///
/// assert_eq!(sanitize_commit("a\u{85}b\u{0}"), Some("ab".to_owned()));
/// assert_eq!(sanitize_commit("\u{0}\u{85}"), None);
/// ```
#[must_use]
pub fn sanitize_commit(text: &str) -> Option<String> {
    let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
    (!cleaned.is_empty() && cleaned.len() <= TextEditError::MAX_TEXT_BYTES).then_some(cleaned)
}
