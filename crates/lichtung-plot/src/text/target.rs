//! Identity of selected text in an accepted native scene.

use crate::elements::ElementRef;
use crate::layout::{LayoutRole, PanelPath};
use crate::render::primitives::CanonicalPlannedText;
use crate::{Error, Result};

/// An actual native declaration or a layout slot in an [`Output`](crate::Output).
///
/// Layout slots select the root by default. Use [`Output::text_metrics_in`](crate::Output::text_metrics_in)
/// for the slot of a specific owner.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextTarget {
    /// The selected Plot or Canvas title.
    Title,
    /// The selected Plot or Canvas subtitle.
    Subtitle,
    /// The selected Plot or Canvas caption.
    Caption,
    /// A Canvas column header by declaration ordinal.
    ColumnHeader(usize),
    /// A Canvas row header by declaration ordinal.
    RowHeader(usize),
    /// A Canvas row title by declaration ordinal.
    RowTitle(usize),
    /// The title of the selected TextPanel.
    TextPanelTitle,
    /// The body of the selected TextPanel.
    TextPanelBody,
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
    /// The selected Plot or Canvas title, including a faceted Plot's own title.
    #[must_use]
    pub const fn title() -> Self {
        Self::Title
    }

    /// The selected Plot or Canvas subtitle.
    #[must_use]
    pub const fn subtitle() -> Self {
        Self::Subtitle
    }

    /// The selected Plot or Canvas caption.
    #[must_use]
    pub const fn caption() -> Self {
        Self::Caption
    }

    /// A Canvas column header by zero-based column-header declaration order.
    /// A spanning header occupies one slot, regardless of its start column.
    #[must_use]
    pub const fn column_header(declaration: usize) -> Self {
        Self::ColumnHeader(declaration)
    }

    /// A Canvas row header by zero-based row-header declaration order.
    /// A spanning header occupies one slot, regardless of its start row.
    #[must_use]
    pub const fn row_header(declaration: usize) -> Self {
        Self::RowHeader(declaration)
    }

    /// A Canvas row title by zero-based row-title declaration order.
    #[must_use]
    pub const fn row_title(declaration: usize) -> Self {
        Self::RowTitle(declaration)
    }

    /// The title at a [`TextPanel`](crate::layout::TextPanel) anchor.
    #[must_use]
    pub const fn text_panel_title() -> Self {
        Self::TextPanelTitle
    }

    /// The body at a [`TextPanel`](crate::layout::TextPanel) anchor.
    #[must_use]
    pub const fn text_panel_body() -> Self {
        Self::TextPanelBody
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

/// Decorations use the accepted layout's role and declaration ordinal.
/// TextPanel rows are distinct slots within one layout node. Ownership
/// comes from the open paint batch, even for empty paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LayoutTextSlot {
    Decoration(LayoutRole, usize),
    TextPanelTitle,
    TextPanelBody,
}

#[derive(Default)]
pub(crate) struct LayoutTexts(std::collections::HashMap<(PanelPath, LayoutTextSlot), SelectedText>);

impl LayoutTexts {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn record(
        &mut self,
        owner: &PanelPath,
        slot: LayoutTextSlot,
        text: SelectedText,
    ) -> Result<()> {
        self.0
            .try_reserve(1)
            .map_err(|error| Error::Render(format!("layout text reservation: {error}").into()))?;
        if self.0.insert((owner.clone(), slot), text).is_some() {
            return Err(Error::Render(
                format!("duplicate layout text {slot:?} at {owner:?}").into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn resolve(
        &self,
        owner: PanelPath,
        slot: LayoutTextSlot,
    ) -> Result<TextOccurrence<'_>> {
        let key = (owner, slot);
        self.0
            .get(&key)
            .cloned()
            .map(TextOccurrence::new)
            .ok_or_else(|| {
                Error::Data(format!("layout text {slot:?} not found at {:?}", key.0).into())
            })
    }
}
