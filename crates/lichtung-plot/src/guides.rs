//! Legend and guide configuration.

pub use crate::spec::{CanvasLegendPolicy, LegendComposition, LegendPolicy, LegendPosition};
pub use crate::text::roles::GuideTextRole;

use std::sync::Arc;

use crate::coordinates::Orientation;
use crate::scales::ContinuousColorScale;
use crate::{Color, Error, NumericFormat, Result, Text};

/// A placement request for a scientific legend in a [`Canvas`](crate::Canvas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legend {
    pub(crate) source: Option<crate::layout::PanelPath>,
}

impl Legend {
    /// Move the complete [`CanvasLegendPolicy::Shared`] legend into this grid slot.
    ///
    /// The Canvas still owns the merged guide. Only one destination may claim it.
    /// With another policy or no visible contributions the slot has no guide ink.
    #[must_use]
    pub const fn shared() -> Self {
        Self { source: None }
    }

    /// Move one Plot's complete legend here under [`CanvasLegendPolicy::PerPlot`].
    ///
    /// Pass an anchor name, a zero-based `(row, column)`, or an actual
    /// [`PanelPath`](crate::layout::PanelPath). The path is resolved on each
    /// layout, so the source may be declared later or replaced. Two claims
    /// on the same Plot are an error. A hidden or absent legend leaves this
    /// panel empty. Shared and Hidden policies leave the request dormant.
    #[must_use]
    pub fn from_panel(path: impl Into<crate::layout::PanelPath>) -> Self {
        Self {
            source: Some(path.into()),
        }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendBody {
    Entries(Arc<[LegendEntry]>),
    Colorbar(Arc<ContinuousColorScale>),
}

/// An independent group of keys or a colorbar for a [`Canvas`](crate::Canvas) panel.
/// Entry indices follow declaration order, even for identical labels or paints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendGroup {
    pub(crate) body: LegendBody,
    pub(crate) orientation: Orientation,
    pub(crate) format: Option<Arc<NumericFormat>>,
    pub(crate) title: Option<Arc<Text>>,
}

impl LegendGroup {
    fn new(body: LegendBody) -> Self {
        Self {
            body,
            title: None,
            orientation: Orientation::Vertical,
            format: None,
        }
    }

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
        Ok(Self::new(LegendBody::Entries(entries.into())))
    }

    /// Explain a continuous scale in its own panel, vertically by default.
    /// An automatic scale has no observations here: supply its limits first
    /// with `scale.domain(Some(ColorDomain::exact(low, high)?))?`.
    /// The bar retains the scale's own alpha ramp at its normalized samples.
    pub fn colorbar(scale: ContinuousColorScale) -> Result<Self> {
        let domain = scale.get_domain().ok_or_else(|| Error::Data(
            "a standalone colorbar requires an explicit color domain; set scale.domain(Some(domain))".into(),
        ))?;
        if let crate::scales::Normalization::Binned { boundaries, .. } = scale.get_normalization() {
            if boundaries.len() < 2
                || boundaries.first() != Some(&domain.minimum())
                || boundaries.last() != Some(&domain.maximum())
            {
                return Err(Error::Data(
                    "a binned colorbar domain must span its declared boundaries".into(),
                ));
            }
        }
        Ok(Self::new(LegendBody::Colorbar(Arc::new(scale))))
    }

    /// Set the direction of increasing values on a colorbar.
    #[must_use]
    pub const fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Format the complete set of colorbar ticks and its optional explanation.
    #[must_use]
    pub fn format(mut self, format: NumericFormat) -> Self {
        self.format = Some(Arc::new(format));
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(title) = &self.title {
            title.validate_content("legend group title")?;
        }
        if matches!(self.body, LegendBody::Entries(_))
            && (self.format.is_some() || self.orientation == Orientation::Horizontal)
        {
            return Err(Error::Data(
                "numeric format and horizontal orientation require a colorbar".into(),
            ));
        }
        Ok(())
    }

    /// Set the section title, using the owning Canvas's guide title role.
    #[must_use]
    pub fn title(mut self, title: impl Into<Text>) -> Self {
        self.title = Some(Arc::new(title.into()));
        self
    }
}
