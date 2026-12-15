//! Legend and guide configuration.

pub(crate) mod symbol;
pub use symbol::{KeySize, LegendSymbol};

pub use crate::spec::{CanvasLegendPolicy, LegendComposition, LegendPolicy, LegendPosition};
pub use crate::text::roles::GuideTextRole;

use std::sync::Arc;

use crate::coordinates::Orientation;
use crate::layout::kernel::{LayoutScalar, SpatialRounding};
use crate::scales::{AlphaMapping, ContinuousColorScale};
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
    /// One visible part of an image key. Images carry no single RGBA paint.
    Image {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based key ordinal in the section.
        index: usize,
        /// Zero-based paint order within the flattened key, including transparent parts.
        part: usize,
    },
    /// One visible part of a callback-built key. No single RGBA paint exists.
    Custom {
        /// Zero-based section in the guide panel.
        section: usize,
        /// Zero-based key ordinal in the section.
        index: usize,
        /// Zero-based paint order within the flattened key, including transparent parts.
        part: usize,
    },
    /// A standalone outline-free fill in [`LegendGroup::entries`], [`LegendGroup::swatches`],
    /// [`LegendGroup::alpha`] or a standalone [`LegendEntry`] / [`LegendSymbol`].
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

#[derive(Debug, Clone)]
pub(crate) struct AlphaSamples(Arc<[f64]>);

impl AlphaSamples {
    pub(crate) fn as_slice(&self) -> &[f64] {
        &self.0
    }
}

impl PartialEq for AlphaSamples {
    fn eq(&self, other: &Self) -> bool {
        self.0
            .iter()
            .map(|value| value.to_bits())
            .eq(other.0.iter().map(|value| value.to_bits()))
    }
}

impl Eq for AlphaSamples {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthoredAlpha {
    pub(crate) mapping: Arc<AlphaMapping>,
    pub(crate) symbol: Arc<LegendSymbol>,
    pub(crate) component: Option<usize>,
    pub(crate) examples: Option<AlphaSamples>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendBody {
    Swatches(Swatches),
    Entries(Arc<[LegendEntry]>),
    Colorbar(Arc<ContinuousColorScale>),
    Alpha(Arc<AuthoredAlpha>),
}

/// An independent group of keys, swatches, a colorbar or an alpha mapping for a
/// [`Canvas`](crate::Canvas) panel or [`LegendContent`] declaration.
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

    /// Explain an explicit [`AlphaMapping`] using a native [`LegendSymbol`].
    ///
    /// Accepts declared `Linear`, `Log10`, `Continuous` (pre-evaluated table),
    /// `Categorical` and `Threshold` mappings, validated on their complete
    /// declaration. A single-part symbol defaults to component `0`; a combined
    /// multi-part symbol requires [`Self::component`] before placement or
    /// [`Legend::groups`].
    pub fn alpha(mapping: AlphaMapping, symbol: LegendSymbol) -> Result<Self> {
        crate::operation::check()?;
        if symbol.0.is_empty() {
            return Err(Error::Data(
                "an alpha legend symbol requires at least one part".into(),
            ));
        }
        mapping.validate_authored()?;
        let component = (symbol.0.len() == 1).then_some(0);
        if let Some(part) = component {
            if matches!(
                symbol.0.get(part),
                Some(
                    crate::guides::symbol::SymbolPart::Image(_)
                        | crate::guides::symbol::SymbolPart::Build(_)
                )
            ) {
                return Err(Error::Data(
                    "alpha legend cannot target an image or callback symbol part".into(),
                ));
            }
        }
        Ok(Self::new(LegendBody::Alpha(
            crate::data::source::source_arc(AuthoredAlpha {
                mapping: crate::data::source::source_arc(mapping)?,
                symbol: crate::data::source::source_arc(symbol)?,
                component,
                examples: None,
            })?,
        )))
    }

    /// Select the zero-based flattened part of an alpha legend's [`LegendSymbol`]
    /// whose body or stroke opacity coefficient is replaced by the mapping.
    pub fn component(mut self, part: usize) -> Result<Self> {
        let LegendBody::Alpha(alpha) = &mut self.body else {
            return Err(Error::Data(
                "component requires an alpha legend group".into(),
            ));
        };
        if part >= alpha.symbol.0.len() {
            return Err(Error::Data(
                format!(
                    "alpha legend component {part} is out of range for symbol with {} part(s)",
                    alpha.symbol.0.len()
                )
                .into(),
            ));
        }
        if matches!(
            alpha.symbol.0.get(part),
            Some(
                crate::guides::symbol::SymbolPart::Image(_)
                    | crate::guides::symbol::SymbolPart::Build(_)
            )
        ) {
            return Err(Error::Data(
                "alpha legend cannot target an image or callback symbol part".into(),
            ));
        }
        if alpha.component != Some(part) {
            Arc::make_mut(alpha).component = Some(part);
        }
        Ok(self)
    }

    /// Supply explicit original-domain samples for a continuous alpha legend
    /// (`Linear`, `Log10` or `Continuous`), preserved in declaration order.
    ///
    /// Samples must be nonempty, finite and within the declared domain. For
    /// `AlphaMapping::Continuous`, every sample must exist in its evaluated table.
    pub fn examples(mut self, samples: impl IntoIterator<Item = f64>) -> Result<Self> {
        let LegendBody::Alpha(alpha) = &mut self.body else {
            return Err(Error::Data("examples require an alpha legend group".into()));
        };
        let validated = alpha.mapping.validate_explicit_examples(samples)?;
        Arc::make_mut(alpha).examples = Some(AlphaSamples(
            crate::decorations::legend::discrete::shared_slice(validated)?,
        ));
        Ok(self)
    }

    /// Set the direction of increasing values on a colorbar or the layout
    /// of a swatch strip. Vertical swatches read from top to bottom.
    #[must_use]
    pub const fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Format the complete set of colorbar ticks, continuous alpha samples or
    /// threshold boundaries and its optional common explanation.
    #[must_use]
    pub fn format(mut self, format: NumericFormat) -> Self {
        self.format = Some(Arc::new(format));
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        crate::operation::check()?;
        if let Some(title) = &self.title {
            title.validate_content("legend group title")?;
        }
        if self.format.is_some() {
            match &self.body {
                LegendBody::Colorbar(_) => {}
                LegendBody::Alpha(alpha) if alpha.mapping.has_numeric_guide() => {}
                LegendBody::Alpha(alpha)
                    if matches!(alpha.mapping.as_ref(), AlphaMapping::Categorical(_)) =>
                {
                    return Err(Error::Data(
                        "numeric format is not supported for categorical alpha legend groups"
                            .into(),
                    ));
                }
                LegendBody::Alpha(_) => {
                    return Err(Error::Data(
                        "numeric format requires numeric alpha samples or threshold boundaries"
                            .into(),
                    ));
                }
                LegendBody::Entries(_) | LegendBody::Swatches(_) => {
                    return Err(Error::Data(
                        "numeric format requires a colorbar or numeric alpha legend group".into(),
                    ));
                }
            }
        }
        if self.orientation == Orientation::Horizontal
            && matches!(self.body, LegendBody::Entries(_) | LegendBody::Alpha(_))
        {
            return Err(Error::Data(
                "horizontal orientation requires a colorbar or swatch strip".into(),
            ));
        }
        if let LegendBody::Alpha(alpha) = &self.body {
            let Some(part) = alpha.component else {
                return Err(Error::Data(
                    "multi-part alpha legend symbol requires explicit component".into(),
                ));
            };
            if part >= alpha.symbol.0.len() {
                return Err(Error::Data(
                    "alpha legend component is out of range for symbol".into(),
                ));
            }
        }
        Ok(())
    }

    /// Set the section title, using the owning guide's title role.
    #[must_use]
    pub fn title(mut self, title: impl Into<Text>) -> Self {
        self.title = Some(Arc::new(title.into()));
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum LegendContentPlan {
    #[default]
    Auto,
    Extend {
        prepend: Arc<[LegendGroup]>,
        append: Arc<[LegendGroup]>,
    },
    Replace(Arc<[LegendGroup]>),
}

fn collect_legend_groups(
    groups: impl IntoIterator<Item = LegendGroup>,
    prefix: &str,
) -> Result<Vec<LegendGroup>> {
    crate::data::source::collect_source(groups.into_iter().enumerate().map(|(index, group)| {
        group
            .validate()
            .map_err(|error| error.with_prefix(&format!("{prefix} {index}")))?;
        Ok(group)
    }))
}

/// Complete content plan for a [`Plot`](crate::Plot) or [`Canvas`](crate::Canvas)
/// [`Shared`](CanvasLegendPolicy::Shared) legend.
///
/// [`Default`] restores automatic legend generation. Incremental additions
/// ([`Self::prepend`], [`Self::append`], [`Self::extend`]) and whole-legend
/// replacement ([`Self::replace`]) are structurally mutually exclusive; passing
/// a plan to `legend_content(...)` replaces the owner's previous plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegendContent {
    pub(crate) plan: LegendContentPlan,
}

impl LegendContent {
    /// Prepend a single authored [`LegendGroup`] before the automatic baseline.
    pub fn prepend(group: LegendGroup) -> Result<Self> {
        Self::extend([group], [])
    }

    /// Append a single authored [`LegendGroup`] after the automatic baseline.
    pub fn append(group: LegendGroup) -> Result<Self> {
        Self::extend([], [group])
    }

    /// Prepend and/or append ordered authored [`LegendGroup`] sections around the
    /// automatic baseline without deduplicating authored items.
    ///
    /// Supplying empty sequences for both sides produces [`Self::default()`].
    pub fn extend(
        prepend: impl IntoIterator<Item = LegendGroup>,
        append: impl IntoIterator<Item = LegendGroup>,
    ) -> Result<Self> {
        crate::operation::check()?;
        let prepend = collect_legend_groups(prepend, "legend prepend group")?;
        let append = collect_legend_groups(append, "legend append group")?;
        if prepend.is_empty() && append.is_empty() {
            return Ok(Self::default());
        }
        prepend
            .len()
            .checked_add(append.len())
            .and_then(|total| u32::try_from(total).ok())
            .ok_or_else(|| {
                Error::Data("LegendContent group count exceeds supported section limit".into())
            })?;
        Ok(Self {
            plan: LegendContentPlan::Extend {
                prepend: crate::decorations::legend::discrete::shared_slice(prepend)?,
                append: crate::decorations::legend::discrete::shared_slice(append)?,
            },
        })
    }

    /// Replace the owner's entire legend with a nonempty ordered sequence of
    /// authored [`LegendGroup`] sections, suppressing automatic sections.
    pub fn replace(groups: impl IntoIterator<Item = LegendGroup>) -> Result<Self> {
        crate::operation::check()?;
        let groups = collect_legend_groups(groups, "legend replacement group")?;
        if groups.is_empty() {
            return Err(Error::Data(
                "LegendContent::replace requires at least one group; use LegendPolicy::Hidden to hide a legend or LegendContent::default() to restore automatic selection"
                    .into(),
            ));
        }
        u32::try_from(groups.len()).map_err(|_| {
            Error::Data("LegendContent group count exceeds supported section limit".into())
        })?;
        Ok(Self {
            plan: LegendContentPlan::Replace(crate::decorations::legend::discrete::shared_slice(
                groups,
            )?),
        })
    }

    /// Whether this plan restores automatic legend generation with no authored groups.
    #[must_use]
    pub const fn is_auto(&self) -> bool {
        matches!(self.plan, LegendContentPlan::Auto)
    }

    /// Whether this plan replaces the entire legend rather than extending it.
    #[must_use]
    pub const fn is_replace(&self) -> bool {
        matches!(self.plan, LegendContentPlan::Replace(_))
    }

    /// Borrow ordered groups prepended before the automatic baseline (`&[]` unless incremental).
    #[must_use]
    pub fn prepend_groups(&self) -> &[LegendGroup] {
        match &self.plan {
            LegendContentPlan::Extend { prepend, .. } => prepend,
            LegendContentPlan::Auto | LegendContentPlan::Replace(_) => &[],
        }
    }

    /// Borrow ordered groups appended after the automatic baseline (`&[]` unless incremental).
    #[must_use]
    pub fn append_groups(&self) -> &[LegendGroup] {
        match &self.plan {
            LegendContentPlan::Extend { append, .. } => append,
            LegendContentPlan::Auto | LegendContentPlan::Replace(_) => &[],
        }
    }

    /// Borrow ordered replacement groups when this plan replaces the entire legend.
    #[must_use]
    pub fn replace_groups(&self) -> Option<&[LegendGroup]> {
        match &self.plan {
            LegendContentPlan::Replace(groups) => Some(groups),
            LegendContentPlan::Auto | LegendContentPlan::Extend { .. } => None,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        crate::operation::check()?;
        match &self.plan {
            LegendContentPlan::Auto => Ok(()),
            LegendContentPlan::Extend { prepend, append } => {
                for (index, group) in prepend.iter().enumerate() {
                    group.validate().map_err(|error| {
                        error.with_prefix(&format!("legend prepend group {index}"))
                    })?;
                }
                for (index, group) in append.iter().enumerate() {
                    group.validate().map_err(|error| {
                        error.with_prefix(&format!("legend append group {index}"))
                    })?;
                }
                prepend
                    .len()
                    .checked_add(append.len())
                    .and_then(|total| u32::try_from(total).ok())
                    .ok_or_else(|| {
                        Error::Data(
                            "LegendContent group count exceeds supported section limit".into(),
                        )
                    })?;
                Ok(())
            }
            LegendContentPlan::Replace(groups) => {
                if groups.is_empty() {
                    return Err(Error::Data(
                        "LegendContent::replace requires at least one group".into(),
                    ));
                }
                for (index, group) in groups.iter().enumerate() {
                    group.validate().map_err(|error| {
                        error.with_prefix(&format!("legend replacement group {index}"))
                    })?;
                }
                u32::try_from(groups.len()).map_err(|_| {
                    Error::Data("LegendContent group count exceeds supported section limit".into())
                })?;
                Ok(())
            }
        }
    }
}
