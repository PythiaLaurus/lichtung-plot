//! Identity of selected text in an accepted native scene.

use crate::elements::ElementRef;
use crate::layout::LayoutRole;
use crate::render::primitives::CanonicalPlannedText;
use crate::{Error, Result};

/// An actual native declaration or a root prose role in an [`Output`](crate::Output).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextTarget {
    /// The root title.
    Title,
    /// The root subtitle.
    Subtitle,
    /// The root caption.
    Caption,
    /// An actual text declaration or its unique owning layer, optionally
    /// narrowed to an original member and panel occurrence.
    Element(ElementRef),
}

impl From<ElementRef> for TextTarget {
    fn from(reference: ElementRef) -> Self {
        Self::Element(reference)
    }
}

impl From<&ElementRef> for TextTarget {
    fn from(reference: &ElementRef) -> Self {
        Self::Element(reference.clone())
    }
}

impl TextTarget {
    /// The root Plot or Canvas title, including a faceted Plot's own title.
    #[must_use]
    pub const fn title() -> Self {
        Self::Title
    }

    /// The root Plot or Canvas subtitle.
    #[must_use]
    pub const fn subtitle() -> Self {
        Self::Subtitle
    }

    /// The root Plot or Canvas caption.
    #[must_use]
    pub const fn caption() -> Self {
        Self::Caption
    }
}

pub(crate) const HEADINGS: [LayoutRole; 3] =
    [LayoutRole::Title, LayoutRole::Subtitle, LayoutRole::Caption];

/// Shared by the measured op and its declaration/member spans. Filled only
/// by the final native capture, never by geometry probes or frozen replay.
pub(crate) type TextCapture = std::sync::OnceLock<CanonicalPlannedText>;

#[derive(Clone)]
pub(crate) enum SelectedText {
    Hidden(f64),
    Placed(CanonicalPlannedText),
}

pub(crate) struct TextOccurrence<'a> {
    pub(crate) selected: SelectedText,
    pub(crate) scopes: Vec<&'a crate::elements::drawn_store::ScopeKind>,
}

impl TextOccurrence<'_> {
    pub(crate) fn new(selected: SelectedText) -> Self {
        Self {
            selected,
            scopes: Vec::new(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct RootTexts([Option<SelectedText>; 3]);

impl RootTexts {
    fn index(role: LayoutRole) -> usize {
        HEADINGS
            .iter()
            .position(|&r| r == role)
            .expect("root heading")
    }

    pub(crate) fn len(&self) -> usize {
        self.0.iter().flatten().count()
    }

    pub(crate) fn record(&mut self, target: LayoutRole, text: SelectedText) -> Result<()> {
        if self.0[Self::index(target)].replace(text).is_some() {
            return Err(Error::Render(
                format!("duplicate root text role {target:?}").into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn resolve(&self, target: LayoutRole) -> Result<&SelectedText> {
        self.0[Self::index(target)].as_ref().ok_or_else(|| {
            Error::Data(format!("root text role {target:?} not found in this output").into())
        })
    }
}
