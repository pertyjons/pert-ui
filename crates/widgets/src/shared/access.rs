//! What a person can do with a control, from its two permissions and its
//! binding.

use crate::{ComponentDetails, InspectValue, Permission, RuntimeError, UpdateContext};

/// What a person can do with a control now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    /// It takes input.
    Editable,
    /// It takes focus and shows its value like an available control, but
    /// refuses changes.
    ReadOnly,
    /// It takes neither focus nor input.
    Unavailable,
}

impl Mode {
    pub(crate) fn is_editable(self) -> bool {
        self == Self::Editable
    }
    pub(crate) fn is_read_only(self) -> bool {
        self == Self::ReadOnly
    }
    /// Whether the control takes focus and is shown as available.
    pub(crate) fn is_available(self) -> bool {
        self != Self::Unavailable
    }
    /// The mode under a restriction to `editable`. A restriction makes an
    /// editable control read-only; an unavailable one stays unavailable.
    pub(crate) fn restricted(self, editable: bool) -> Self {
        match self {
            Self::Editable if !editable => Self::ReadOnly,
            mode => mode,
        }
    }
    /// Reports the mode to inspection under the names every control that edits
    /// a value uses.
    pub(crate) fn report(self, details: &mut ComponentDetails) {
        details
            .properties
            .insert("enabled".into(), InspectValue::Bool(self.is_available()));
        details
            .properties
            .insert("read_only".into(), InspectValue::Bool(self.is_read_only()));
        details.validation.interactive = self.is_editable();
    }
}

/// A control's permissions with what was last read from them.
#[derive(Clone, Debug)]
pub(crate) struct Access {
    enablement: Permission,
    editability: Permission,
    enabled: bool,
    editable: bool,
    /// What the binding allows, for a control that has one.
    binding: Mode,
}

impl Default for Access {
    fn default() -> Self {
        Self {
            enablement: Permission::allowed(),
            editability: Permission::allowed(),
            enabled: true,
            editable: true,
            binding: Mode::Editable,
        }
    }
}

impl Access {
    /// Adds a condition for using the control at all.
    pub(crate) fn enable(&mut self, permission: impl Into<Permission>) {
        self.enablement = std::mem::take(&mut self.enablement).and(permission);
        self.apply_fixed();
    }
    /// Adds a condition for changing its value.
    pub(crate) fn permit_editing(&mut self, permission: impl Into<Permission>) {
        self.editability = std::mem::take(&mut self.editability).and(permission);
        self.apply_fixed();
    }
    pub(crate) fn enablement(&self) -> &Permission {
        &self.enablement
    }
    /// What a fixed permission decides holds before the next read.
    fn apply_fixed(&mut self) {
        self.enabled = self.enablement.fixed().unwrap_or(self.enabled);
        self.editable = self.editability.fixed().unwrap_or(self.editable);
    }
    pub(crate) fn mode(&self) -> Mode {
        if self.enabled {
            self.binding.restricted(self.editable)
        } else {
            Mode::Unavailable
        }
    }
    /// The mode now, for an event that comes before the update of a change:
    /// the permissions are read without subscribing. Only the update enables a
    /// disabled control again, as it also gives it back what it dropped.
    pub(crate) fn current(&self) -> Result<Mode, RuntimeError> {
        Ok(if self.enabled && self.enablement.get()? {
            self.binding.restricted(self.editability.get()?)
        } else {
            Mode::Unavailable
        })
    }
    /// Takes over the permissions of another description, and returns whether
    /// they differ. The caller ends input that the new mode no longer allows.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        let same = self.enablement.same_as(&next.enablement)
            && self.editability.same_as(&next.editability);
        self.enablement = next.enablement;
        self.editability = next.editability;
        self.apply_fixed();
        !same
    }
    /// Takes over what the binding allows before the next read.
    pub(crate) fn bind(&mut self, binding: Mode) {
        self.binding = binding;
    }
    /// Reads the permissions and keeps what the binding allows.
    pub(crate) fn reread(&mut self, cx: &mut UpdateContext) -> Result<Mode, RuntimeError> {
        self.read_with(cx, self.binding)
    }
    /// Reads the permissions of a control without a binding.
    pub(crate) fn read(&mut self, cx: &mut UpdateContext) -> Result<Mode, RuntimeError> {
        self.read_with(cx, Mode::Editable)
    }
    /// Reads the permissions, which restrict further what `binding` allows.
    pub(crate) fn read_with(
        &mut self,
        cx: &mut UpdateContext,
        binding: Mode,
    ) -> Result<Mode, RuntimeError> {
        let enabled = self.enablement.read_paint(cx)?;
        let editable = self.editability.read_paint(cx)?;
        self.enabled = enabled;
        self.editable = editable;
        self.binding = binding;
        Ok(self.mode())
    }
}

#[cfg(test)]
mod tests;
