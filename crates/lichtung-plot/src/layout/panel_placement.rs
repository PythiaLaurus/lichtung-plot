//! Editable Canvas free-item placement registration value.

use crate::composition::Placement;

/// One editable free-item declaration: an optional same-level panel name and
/// the complete native [`Placement`] to register.
///
/// The name belongs to this panel declaration and shares the Canvas-level
/// uniqueness namespace with grid slots and other free items.
#[derive(Clone)]
#[must_use]
pub struct PanelPlacement {
    name: Option<String>,
    placement: Placement,
}

impl PanelPlacement {
    /// Register an unnamed placement declaration.
    pub const fn new(placement: Placement) -> Self {
        Self {
            name: None,
            placement,
        }
    }

    /// Register a named placement declaration, validating the authored name.
    pub fn named(name: impl AsRef<str>, placement: Placement) -> crate::Result<Self> {
        let name = name.as_ref();
        if name.is_empty() {
            return Err(crate::Error::Data(
                "Canvas panel name must not be empty".into(),
            ));
        }
        Ok(Self {
            name: Some(crate::data::source::copy_source_string(name)?),
            placement,
        })
    }

    /// The optional authored panel name for this declaration.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Borrow the complete native placement.
    pub const fn placement(&self) -> &Placement {
        &self.placement
    }

    pub(crate) fn into_parts(self) -> (Option<String>, Placement) {
        (self.name, self.placement)
    }
}

impl From<Placement> for PanelPlacement {
    fn from(placement: Placement) -> Self {
        Self::new(placement)
    }
}

impl<S: AsRef<str>> From<(S, Placement)> for PanelPlacement {
    fn from((name, placement): (S, Placement)) -> Self {
        Self {
            name: Some(name.as_ref().to_owned()),
            placement,
        }
    }
}

impl<S: AsRef<str>> From<(S, &Placement)> for PanelPlacement {
    fn from((name, placement): (S, &Placement)) -> Self {
        Self {
            name: Some(name.as_ref().to_owned()),
            placement: placement.clone(),
        }
    }
}
