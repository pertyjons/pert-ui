//! Choices and groups of choices offered by selection controls.

use crate::shared::adopt::{adopt, adopt_source};
use crate::*;

/// One stable typed choice, independent of its label or presentation order.
/// Values must be unique within a control. Disabled choices remain visible and
/// may represent an external selection, but cannot be chosen through input.
/// A [`ChoiceGroup`] gives choices a heading in a dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Choice<T> {
    pub(crate) value: T,
    pub(crate) label: String,
    description: String,
    group: String,
    content: RichText,
    caption: RichText,
    leading: Option<IconSource>,
    trailing: Option<IconSource>,
    pub(crate) enabled: bool,
}
impl<T> Choice<T> {
    /// Creates an enabled option. Use durable values, not display indices.
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self::from_rich(value, RichText::from(label.into()))
    }
    /// Creates an icon-only option with an accessible name that is not drawn.
    pub fn icon(value: T, icon: impl Into<IconSource>, name: impl Into<String>) -> Self {
        let mut choice = Self::from_rich(value, RichText::new().icon(icon));
        choice.label = name.into();
        choice
    }
    pub(crate) fn from_rich(value: T, content: RichText) -> Self {
        Self {
            value,
            label: content.plain_text(),
            description: String::new(),
            group: String::new(),
            caption: content.clone(),
            content,
            leading: None,
            trailing: None,
            enabled: true,
        }
    }
    fn compose(&mut self) {
        self.content = crate::shared::caption::adorned_content(
            &self.caption,
            self.leading.as_ref(),
            self.trailing.as_ref(),
        )
        .into_owned();
    }
    /// Replaces the caption and inspection label, preserving icon slots and value.
    /// Compose multiple icons in rich content when more than one per side is needed.
    pub fn rich_label(mut self, content: RichText) -> Self {
        self.set_content(content);
        self
    }
    /// Replaces the leading icon slot using the shared mapping and themed gap.
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.leading = Some(icon.into());
        self.compose();
        self
    }
    /// Replaces the trailing icon slot using the shared mapping and themed gap.
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.trailing = Some(icon.into());
        self.compose();
        self
    }
    /// Styled display content, independent of the plain inspection label and value.
    pub fn content(&self) -> &RichText {
        &self.content
    }
    /// Excludes this option from pointer and keyboard selection.
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
    /// Replaces the help for this option in an open selection list. Empty text clears it.
    ///
    /// An open [`Select`] or [`InlineSelect`] shows the highlighted option’s
    /// text below its rows. Browsing keeps the current value until selection.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, InlineSelect, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let subdivision = ui.signal(4);
    /// let control = InlineSelect::new(&ui, subdivision, [
    ///     Choice::new(4, "Quarter").with_description("Snap to quarter notes."),
    ///     Choice::new(8, "Eighth").with_description("Snap to eighth notes."),
    /// ])?;
    /// # Ok::<(), pert_ui::ChoiceError>(())
    /// ```
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// The option's browsing help, absent by default.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        (!self.description.is_empty()).then_some(self.description.as_str())
    }

    /// The label of the [`ChoiceGroup`] this choice was built in, absent for
    /// a choice outside a group or in a group whose label is empty or only
    /// whitespace.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        (!self.group.trim().is_empty()).then_some(self.group.as_str())
    }

    /// Places the choice in the group labeled `group`; blank text is none.
    pub(crate) fn in_group(mut self, group: &str) -> Self {
        if group.trim().is_empty() {
            self.group.clear();
        } else {
            group.clone_into(&mut self.group);
        }
        self
    }
    pub(crate) fn semantic_item(&self) -> crate::SemanticItem {
        let mut item = crate::SemanticItem::new(self.label());
        item.description = self.description().map(str::to_owned);
        item.group = self.group().map(str::to_owned);
        item
    }
    /// The content a closed dropdown shows for this choice: the group's label
    /// and a `›` before the choice's own content, so a label such as "Out"
    /// names its group outside the list as well. The separator is text, so the
    /// plain text reads "LFO 1 › Out". They are muted in an `inline` dropdown;
    /// on the fill of a framed one muted text would be too faint.
    pub(crate) fn presented(&self, inline: bool) -> RichText {
        let Some(group) = self.group() else {
            return self.content.clone();
        };
        let prefix = format!("{group} \u{203a} ");
        if !inline && let Some(plain) = self.content.as_plain() {
            return RichText::from(prefix + plain);
        }
        let prefix = TextSpan::new(prefix);
        let mut shown = RichText::new().span(if inline {
            prefix.color_role(ColorRole::Muted)
        } else {
            prefix
        });
        shown.push_rich(&self.content);
        shown
    }
    /// Stable application value associated with this option.
    pub fn value(&self) -> &T {
        &self.value
    }
    /// User-facing label; not an identity.
    pub fn label(&self) -> &str {
        &self.label
    }
    /// Whether user input may select this option.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
    pub(crate) fn set_content(&mut self, content: RichText) {
        self.label = content.plain_text();
        self.caption = content;
        self.compose();
    }
    pub(crate) fn set_enabled(&mut self, enabled: bool) -> bool {
        let changed = self.enabled != enabled;
        self.enabled = enabled;
        changed
    }
}

/// Choices that a dropdown presents under one heading, such as the outputs
/// of one module.
///
/// A group is a way to build choices, not a level of the value: it yields its
/// choices in order, each carrying the group's label ([`Choice::group`]), and
/// a control still takes one flat list. Values, their uniqueness and the
/// presentation order are those of the flat list, so a group needs no value
/// of its own and two groups may share a label. Flatten the groups into the
/// list a control takes, together with choices outside any group. A choice
/// parameter's groups come from its specification's
/// [`ChoiceOptionGroup`](crate::ChoiceOptionGroup)s.
///
/// [`Select`] and [`InlineSelect`] show a heading before each run of choices
/// whose group differs from the choice before it, and a divider where grouped
/// choices give way to ungrouped ones, so keep a group's choices together.
/// Headings are neither highlighted nor chosen, and the keyboard passes over
/// them. A closed dropdown shows a grouped choice as its group's label and
/// its own label, such as "LFO 1 › Out", with the group muted in an [`InlineSelect`]. Inspection
/// reports each item's group
/// ([`SemanticItem::group`](crate::SemanticItem::group)). Other choice
/// controls keep the group on their choices and present them as before.
/// Inspection keeps the choice's own label as its name and in the chosen
/// value's `label`, with the group beside it in the value's `group`
/// ([`SemanticValue::Choice`](crate::SemanticValue::Choice)), so a reader
/// tells two "Out" choices apart without reading the items. The label is presentation text; a label that is
/// empty or only whitespace is no group. Building a choice into a second
/// group replaces its group.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, ChoiceGroup, Runtime, Select};
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let source = ui.signal("none");
/// let options = [Choice::new("none", "None")]
///     .into_iter()
///     .chain(ChoiceGroup::new("LFO 1", [Choice::new("lfo1-out", "Out")]))
///     .chain(ChoiceGroup::new("Envelope 1", [
///         Choice::new("env1-out", "Out"),
///         Choice::new("env1-inverted", "Inverted"),
///     ]));
/// let select = Select::new(&ui, source, options)?;
/// # Ok::<(), pert_ui::ChoiceError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct ChoiceGroup<T> {
    label: String,
    choices: Vec<Choice<T>>,
}
impl<T> ChoiceGroup<T> {
    /// Collects `choices` under the heading `label`, in their order.
    pub fn new(label: impl Into<String>, choices: impl IntoIterator<Item = Choice<T>>) -> Self {
        Self {
            label: label.into(),
            choices: choices.into_iter().collect(),
        }
    }
    /// The heading text, verbatim.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}
impl<T> IntoIterator for ChoiceGroup<T> {
    type Item = Choice<T>;
    type IntoIter = std::vec::IntoIter<Choice<T>>;
    /// Yields the choices in order, each carrying this group's label.
    fn into_iter(self) -> Self::IntoIter {
        let Self { label, mut choices } = self;
        let group = if label.trim().is_empty() {
            String::new()
        } else {
            label
        };
        for choice in &mut choices {
            choice.group.clone_from(&group);
        }
        choices.into_iter()
    }
}

pub(crate) fn validate<T: Eq>(choices: &[Choice<T>]) -> Result<(), ChoiceError> {
    for (second, choice) in choices.iter().enumerate() {
        if let Some(first) = choices[..second]
            .iter()
            .position(|old| old.value == choice.value)
        {
            return Err(ChoiceError::DuplicateValue { first, second });
        }
    }
    Ok(())
}

/// The options a control offers: fixed ones, those of a signal, or those its
/// binding supplies. A list with equal values is refused, and the last valid
/// one stays.
#[derive(Clone)]
pub(crate) struct Options<T> {
    list: Vec<Choice<T>>,
    source: Option<ReadSignal<Vec<Choice<T>>>>,
}
impl<T> From<Vec<Choice<T>>> for Options<T> {
    fn from(list: Vec<Choice<T>>) -> Self {
        Self { list, source: None }
    }
}
impl<T> std::ops::Deref for Options<T> {
    type Target = [Choice<T>];
    fn deref(&self) -> &[Choice<T>] {
        &self.list
    }
}
impl<T> std::ops::DerefMut for Options<T> {
    fn deref_mut(&mut self) -> &mut [Choice<T>] {
        &mut self.list
    }
}
impl<T: Clone + Eq + 'static> Options<T> {
    /// Follows `source`, which is empty until the first update reads it.
    pub(crate) fn follow(source: ReadSignal<Vec<Choice<T>>>) -> Self {
        Self {
            list: Vec::new(),
            source: Some(source),
        }
    }
    /// Takes over another description's options, and returns whether they or
    /// their source differ. `supplied` tells that the binding supplies them,
    /// which the coming update reads.
    pub(crate) fn reconcile(&mut self, next: Self, supplied: bool) -> bool {
        let changed = adopt_source(&mut self.source, next.source);
        let fixed = self.source.is_none() && !supplied;
        (fixed && adopt(&mut self.list, next.list)) || changed
    }
    /// Reads the options from their source, or takes those the binding
    /// `supplied`, and returns whether they differ.
    pub(crate) fn read(
        &mut self,
        cx: &mut UpdateContext,
        supplied: Option<Vec<Choice<T>>>,
    ) -> Result<bool, RuntimeError> {
        let read = match &self.source {
            Some(source) => Some(cx.read(source)?),
            None => supplied,
        };
        let Some(read) = read.filter(|read| *read != self.list) else {
            return Ok(false);
        };
        validate(&read)?;
        self.list = read;
        Ok(true)
    }
    pub(crate) fn any_enabled(&self) -> bool {
        self.iter().any(Choice::is_enabled)
    }
}
