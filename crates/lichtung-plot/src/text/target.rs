//! Identity of selected text in an accepted native root.

use crate::layout::{text::ResolvedTextContent, LayoutRole};
use crate::render::primitives::CanonicalPlannedText;
use crate::{Error, Result};
use std::sync::Arc;

/// A text role on the native root of an [`Output`](crate::Output).
/// These targets never search child panels or match the displayed spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextTarget(LayoutRole);

impl TextTarget {
    /// The root Plot or Canvas title, including a faceted Plot's own title.
    #[must_use]
    pub const fn title() -> Self {
        Self(LayoutRole::Title)
    }

    /// The root Plot or Canvas subtitle.
    #[must_use]
    pub const fn subtitle() -> Self {
        Self(LayoutRole::Subtitle)
    }

    /// The root Plot or Canvas caption.
    #[must_use]
    pub const fn caption() -> Self {
        Self(LayoutRole::Caption)
    }

    pub(crate) const HEADINGS: [Self; 3] = [Self::title(), Self::subtitle(), Self::caption()];

    pub(crate) const fn role(self) -> LayoutRole {
        self.0
    }

    fn index(self) -> usize {
        Self::HEADINGS
            .iter()
            .position(|&role| role == self)
            .expect("root heading")
    }
}

/// Hidden text has selected content but no draw command. Otherwise share
/// the canonical command, including suppressed paint and empty lines.
#[derive(Clone)]
pub(crate) enum SelectedText {
    Hidden(Arc<ResolvedTextContent>),
    Placed(CanonicalPlannedText),
}

#[derive(Clone, Default)]
pub(crate) struct RootTexts([Option<SelectedText>; 3]);

impl RootTexts {
    pub(crate) fn len(&self) -> usize {
        self.0.iter().flatten().count()
    }

    pub(crate) fn record(&mut self, target: TextTarget, text: SelectedText) -> Result<()> {
        if self.0[target.index()].replace(text).is_some() {
            return Err(Error::Render(
                format!("duplicate root text role {:?}", target.role()).into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn resolve(&self, target: TextTarget) -> Result<&SelectedText> {
        self.0[target.index()].as_ref().ok_or_else(|| {
            Error::Data(
                format!(
                    "root text role {:?} not found in this output",
                    target.role()
                )
                .into(),
            )
        })
    }
}
