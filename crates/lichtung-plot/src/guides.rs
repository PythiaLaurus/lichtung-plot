//! Legend and guide configuration.

pub use crate::spec::{CanvasLegendPolicy, LegendComposition, LegendPolicy, LegendPosition};
pub use crate::text::roles::GuideTextRole;

use std::sync::Arc;

use crate::{Color, Error, Result, Text};

/// A placement request for a scientific legend in a [`Canvas`](crate::Canvas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Legend;

impl Legend {
    /// Move the complete [`CanvasLegendPolicy::Shared`] legend into this grid slot.
    ///
    /// The Canvas still owns the merged guide. Only one destination may claim it.
    /// With another policy or no visible contributions the slot has no guide ink.
    #[must_use]
    pub const fn shared() -> Self {
        Self
    }
}

/// Explanatory ink returned by [`Hit::guide`](crate::elements::Hit::guide).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GuideHit {
    /// A literal fill in [`LegendGroup::entries`], independent of observations.
    Swatch {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based declaration ordinal, including any transparent entries.
        index: usize,
        /// Original RGBA paint, before compositing.
        color: Color,
    },
}

/// A literal key in an authored legend, independent of scientific mappings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegendSymbol {
    pub(crate) fill: Color,
}

impl LegendSymbol {
    /// A solid swatch with the supplied RGBA paint and no outline.
    #[must_use]
    pub const fn fill(color: Color) -> Self {
        Self { fill: color }
    }
}

/// One authored label and its explanatory key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendEntry {
    pub(crate) label: Arc<Text>,
    pub(crate) symbol: LegendSymbol,
}

impl LegendEntry {
    /// Pair the original text, including any styled runs, with its symbol.
    pub fn new(label: impl Into<Text>, symbol: LegendSymbol) -> Self {
        Self {
            label: Arc::new(label.into()),
            symbol,
        }
    }
}

/// An independent group of keys for a [`Canvas`](crate::Canvas) panel.
/// Entry indices follow declaration order, even for identical labels or paints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendGroup {
    pub(crate) entries: Arc<[LegendEntry]>,
    pub(crate) title: Option<Arc<Text>>,
}

impl LegendGroup {
    /// Declare a nonempty sequence of keys, initially without a title.
    pub fn entries(entries: impl IntoIterator<Item = LegendEntry>) -> Result<Self> {
        let entries = crate::data::source::collect_source(entries.into_iter().map(|entry| {
            entry.label.validate_content("legend entry label")?;
            Ok(entry)
        }))?;
        if entries.is_empty() {
            return Err(Error::Data(
                "LegendGroup requires at least one entry".into(),
            ));
        }
        Ok(Self {
            entries: entries.into(),
            title: None,
        })
    }

    /// Set the section title, using the owning Canvas's guide title role.
    #[must_use]
    pub fn title(mut self, title: impl Into<Text>) -> Self {
        self.title = Some(Arc::new(title.into()));
        self
    }
}
