//! Legend and guide configuration.

pub(crate) mod symbol;
pub use symbol::LegendSymbol;

pub use crate::spec::{CanvasLegendPolicy, LegendComposition, LegendPolicy, LegendPosition};
pub use crate::text::roles::GuideTextRole;

use std::sync::Arc;

use crate::coordinates::Orientation;
use crate::layout::kernel::{LayoutScalar, SpatialRounding};
use crate::scales::ContinuousColorScale;
use crate::{Color, Error, NumericFormat, Result, Text};

/// The declared origin or authored sections of a [`Legend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LegendSource<'a> {
    /// The Canvas's complete [`CanvasLegendPolicy::Shared`] legend.
    Shared,
    /// One Plot's complete legend addressed by its original
    /// [`PanelPath`](crate::layout::PanelPath).
    Panel(&'a crate::layout::PanelPath),
    /// Nonempty ordered authored [`LegendGroup`] sections.
    Groups(&'a [LegendGroup]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendKind {
    Shared,
    Panel(crate::layout::PanelPath),
    Authored(Arc<[LegendGroup]>),
}

/// A legend declaration for a [`Canvas`](crate::Canvas) grid slot: either the
/// Canvas's shared guide, one Plot's routed legend, or one or more independent
/// authored [`LegendGroup`] sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legend {
    pub(crate) kind: LegendKind,
}

impl Legend {
    /// Move the complete [`CanvasLegendPolicy::Shared`] legend into this grid slot.
    ///
    /// The Canvas still owns the merged guide. Only one destination may claim it.
    /// With another policy or no visible contributions the slot has no guide ink.
    #[must_use]
    pub const fn shared() -> Self {
        Self {
            kind: LegendKind::Shared,
        }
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
            kind: LegendKind::Panel(path.into()),
        }
    }

    /// Stack one or more independent [`LegendGroup`] sections top to bottom in
    /// declaration order within one [`Canvas`](crate::Canvas) panel.
    ///
    /// Each group keeps its own declared orientation, titles, labels, RGBA
    /// paints, colorbar domain and numeric callbacks, independent of the
    /// Canvas's `Shared`, `PerPlot` or `Hidden` legend policy. Groups are
    /// validated in order before construction succeeds.
    pub fn groups(groups: impl IntoIterator<Item = LegendGroup>) -> Result<Self> {
        let groups = crate::data::source::collect_source(groups.into_iter().enumerate().map(
            |(index, group)| {
                group
                    .validate()
                    .map_err(|error| error.with_prefix(&format!("legend group {index}")))?;
                Ok(group)
            },
        ))?;
        if groups.is_empty() {
            return Err(Error::Data("Legend requires at least one group".into()));
        }
        u32::try_from(groups.len()).map_err(|_| {
            Error::Data("Legend group count exceeds supported section limit".into())
        })?;
        Ok(Self {
            kind: LegendKind::Authored(crate::decorations::legend::discrete::shared_slice(groups)?),
        })
    }

    /// Read the declared source or authored groups without copying.
    #[must_use]
    pub fn source(&self) -> LegendSource<'_> {
        match &self.kind {
            LegendKind::Shared => LegendSource::Shared,
            LegendKind::Panel(path) => LegendSource::Panel(path),
            LegendKind::Authored(groups) => LegendSource::Groups(groups),
        }
    }
}

mod tick;
pub use tick::AxisTickHit;

/// Explanatory ink returned by [`Hit::guide`](crate::elements::Hit::guide).
///
/// [`Hit::panel`](crate::elements::Hit::panel) identifies the Canvas destination.
/// Section and member indices refer to the complete prepared guide, before text
/// visibility or clipping, including when routed by [`Legend::from_panel`] or
/// [`Legend::shared`]. No observation or layer is implied.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum GuideHit {
    /// Visible ink of a numeric colorbar label, independent of its formatting.
    ColorbarTick {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based position in the source tick set.
        index: usize,
        /// Original value before normalization, scaling and formatting.
        value: f64,
    },
    /// A painted interval of a boundary-binned colorbar.
    ColorbarBin {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based interval in the source boundaries.
        index: usize,
        /// Original lower boundary.
        lower: f64,
        /// Original upper boundary.
        upper: f64,
        /// Included endpoints, including the two outer limits.
        closed: crate::data::IntervalClosed,
        /// The bin's actual RGBA paint before compositing.
        color: Color,
    },
    /// One native part of an authored key. Body and outline share one owner.
    Symbol {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based key ordinal in the section.
        index: usize,
        /// Zero-based paint order within the flattened key, including transparent parts.
        part: usize,
        /// Original point fill, line stroke or polygon fill RGBA.
        color: Color,
        /// Independent outline RGBA, including a structurally present transparent outline.
        outline: Option<Color>,
    },
    /// A standalone outline-free fill in [`LegendGroup::entries`] or [`LegendGroup::swatches`].
    Swatch {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based declaration ordinal, including any transparent entries.
        index: usize,
        /// Original RGBA paint, before compositing.
        color: Color,
    },
    /// A visible major or minor tick mark or label on an independent axis.
    AxisTick(AxisTickHit),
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
pub(crate) struct Swatches {
    pub(crate) colors: Arc<[Color]>,
    pub(crate) labels: Arc<[Text]>,
    pub(crate) cell_size: Option<LayoutScalar>,
}

impl Swatches {
    /// Keep every boundary exactly representable when projecting to CSS pixels.
    pub(crate) fn span(&self, step: i64) -> Result<i64> {
        i64::try_from(self.colors.len())
            .ok()
            .and_then(|n| n.checked_mul(step))
            .filter(|&total| total <= 1 << 53)
            .ok_or_else(|| Error::Data("swatch strip exceeds representable CSS dimensions".into()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendBody {
    Swatches(Swatches),
    Entries(Arc<[LegendEntry]>),
    Colorbar(Arc<ContinuousColorScale>),
}

/// An independent group of keys, swatches or a colorbar for a [`Canvas`](crate::Canvas) panel.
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

    /// Place equal, contiguous color samples, left to right by default.
    ///
    /// Accepts a borrowed [`QualitativePalette`](crate::scales::QualitativePalette)
    /// or a slice of opaque or RGBA colors. Supplied repeats and transparent
    /// cells retain their positions. No labels are inferred.
    pub fn swatches<C: Copy + Into<Color>>(palette: impl AsRef<[C]>) -> Result<Self> {
        let colors = crate::data::source::collect_source(
            palette.as_ref().iter().map(|&color| Ok(color.into())),
        )?;
        if colors.is_empty() {
            return Err(Error::Data(
                "a swatch strip requires at least one color".into(),
            ));
        }
        Ok(Self::new(LegendBody::Swatches(Swatches {
            colors: colors.into(),
            labels: Arc::default(),
            cell_size: None,
        }))
        .orientation(Orientation::Horizontal))
    }

    /// Supply one label per swatch, including transparent cells, in declaration order.
    pub fn labels(mut self, labels: impl IntoIterator<Item = impl Into<Text>>) -> Result<Self> {
        let LegendBody::Swatches(strip) = &mut self.body else {
            return Err(Error::Data("labels require a swatch strip".into()));
        };
        let labels = crate::data::source::collect_source(labels.into_iter().map(|label| {
            let text = label.into();
            text.validate_content("swatch label")?;
            Ok(text)
        }))?;
        if labels.len() != strip.colors.len() {
            return Err(Error::Data(
                format!(
                    "expected one label per swatch ({}); got {}",
                    strip.colors.len(),
                    labels.len()
                )
                .into(),
            ));
        }
        strip.labels = labels.into();
        Ok(self)
    }

    /// Fix each square swatch's side length in CSS pixels. By default the
    /// guide key width sets the thickness and labels can lengthen the strip.
    pub fn cell_size(mut self, pixels: f64) -> Result<Self> {
        let LegendBody::Swatches(strip) = &mut self.body else {
            return Err(Error::Data("cell_size requires a swatch strip".into()));
        };
        let size = LayoutScalar::from_css_pixels(pixels, SpatialRounding::NearestEven)
            .ok()
            .filter(|size| size.quanta() > 0)
            .ok_or_else(|| {
                Error::Data(
                    "swatch cell_size must be finite, positive and representable in CSS quanta"
                        .into(),
                )
            })?;
        strip.span(size.quanta())?;
        strip.cell_size = Some(size);
        Ok(self)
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

    /// Set the direction of increasing values on a colorbar or the layout
    /// of a swatch strip. Vertical swatches read from top to bottom.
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
        if self.format.is_some() && !matches!(self.body, LegendBody::Colorbar(_)) {
            return Err(Error::Data("numeric format requires a colorbar".into()));
        }
        if self.orientation == Orientation::Horizontal
            && matches!(self.body, LegendBody::Entries(_))
        {
            return Err(Error::Data(
                "horizontal orientation requires a colorbar or swatch strip".into(),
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
