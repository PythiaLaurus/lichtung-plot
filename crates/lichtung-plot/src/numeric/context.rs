//! Library-created borrowed numeric views; no geometry or mutable renderer escapes.

use super::format::NumericFormat;
use super::prefixes::selection::SelectedScale;
use super::set::FormattedSet;
use crate::{
    coordinates::{AxisRef, AxisScale},
    formatting::{NumericFactor, NumericLocale, NumericRate, NumericUnit},
    layout::FacetCell,
    plots::PlotKind,
    Result, Text,
};

/// Complete numeric consumer, independent of its selected typography.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NumericRole {
    /// Horizontal ticks.
    XAxis,
    /// Vertical ticks.
    YAxis,
    /// Continuous color guide.
    ContinuousColor,
    /// Active finite cell values.
    HeatmapValues,
    /// Finite body values in one original table column.
    TableValues,
    /// Available point-only estimates.
    CoefficientLabels,
    /// Prepared numeric bar labels.
    BarLabels,
    /// Eligible base/terminal totals.
    WaterfallTotals,
    /// Stage funnel formatted stage value labels.
    StageFunnelValues,
    /// Stage funnel formatted stage percentage labels.
    StageFunnelPercents,
    /// Single-metric indicator primary value.
    IndicatorNumber,
    /// Single-metric indicator absolute or relative delta.
    IndicatorDelta,
    /// Original representative values or thresholds of a point-alpha guide.
    PointAlphaLabels,
    /// Original representative values or thresholds of a line-alpha guide.
    LineAlphaLabels,
    /// Original representative values or thresholds of a fill-alpha guide.
    FillAlphaLabels,
    /// Horizontal minor axis ticks.
    XMinorAxis,
    /// Vertical minor axis ticks.
    YMinorAxis,
    /// Major ticks on a secondary (converted or independent) axis.
    SecondaryAxis,
    /// Minor ticks on a secondary axis.
    SecondaryMinorAxis,
    /// Major ticks on a floating axis.
    FloatingAxis,
    /// Minor ticks on a floating axis.
    FloatingMinorAxis,
    /// Representative values of a point-size guide.
    PointSizeLabels,
    /// Representative values of a line-width guide.
    LineWidthLabels,
}
/// Whether a set is an intrinsic preference or a reached actual source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericPurpose {
    /// Low/mid/high preference, not a required unique source.
    IntrinsicProbe,
    /// Actual semantic occurrences.
    ActualSet,
}
/// Scientific domain provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericRangeOrigin {
    /// Locally automatic.
    Automatic,
    /// Caller-configured limits.
    Explicit,
    /// Parent-resolved scientific limits.
    ParentResolved,
}

/// Exact operand representation, borrowing arbitrary-size values from the source.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum NumericOperand<'a> {
    /// The represented finite ordinary operand.
    Binary64(f64),
    /// An exact signed integer of arbitrary magnitude.
    Integer(&'a crate::data::ExactInteger),
    /// An exact decimal: coefficient times ten to the negative scale.
    Decimal {
        /// Original signed, unscaled integer.
        coefficient: &'a crate::data::ExactInteger,
        /// Original scale, retaining trailing zeroes.
        scale: i32,
    },
    /// A mathematical power, not a rounded physical `powf` result.
    PowerOfTen {
        /// The exact represented exponent.
        exponent: f64,
    },
    /// Exact anchored geometric operand, retaining its original ratio direction.
    Multiplicative {
        /// Supplied positive binary64 anchor.
        anchor: f64,
        /// Supplied positive binary64 ratio, other than one.
        ratio: f64,
        /// Exact signed integral index in canonical ASCII decimal.
        index: &'a str,
    },
}

/// Raw semantic identity, before display aliases.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum NumericIdentity<'a> {
    /// A generated position in its original complete source order.
    Tick {
        /// Owning coordinate.
        axis: AxisRef,
        /// Original occurrence.
        source_index: usize,
    },
    /// A final-domain guide position.
    GuideTick {
        /// Original occurrence.
        source_index: usize,
    },
    /// Raw cell keys.
    HeatmapCell {
        /// Raw row level.
        row: &'a crate::data::RawKey,
        /// Raw column level.
        column: &'a crate::data::RawKey,
    },
    /// Original address of a numeric table body cell.
    TableCell {
        /// Zero-based body row, independent of headers and spans.
        row_slot: usize,
        /// Bound observation ID, if present.
        row_id: Option<usize>,
        /// Original column key, independent of the displayed heading.
        column_key: &'a crate::data::RawKey,
    },
    /// Raw available estimate category.
    EstimateRow {
        /// Raw category level.
        category: &'a str,
    },
    /// Raw prepared bar entity keys.
    BarEntity {
        /// Raw category level.
        category: &'a str,
        /// Optional raw series level.
        series: Option<&'a str>,
    },
    /// Base total.
    WaterfallBase,
    /// Terminal total.
    WaterfallTerminal,
    /// Stage funnel stage record (original stage key and optional series key).
    StageFunnelStage {
        /// Original stage key.
        stage: &'a crate::data::RawKey,
        /// Optional original series key.
        series: Option<&'a crate::data::RawKey>,
    },
    /// Single-metric indicator primary value.
    IndicatorNumber,
    /// Single-metric indicator absolute or relative delta.
    IndicatorDelta,
    /// An intrinsic low/mid/high preference.
    Probe {
        /// Probe occurrence.
        index: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasPanelOrigin {
    Grid(usize, usize),
    Free(usize),
}

impl CanvasPanelOrigin {
    pub(crate) const fn grid_cell(self) -> Option<(usize, usize)> {
        match self {
            Self::Grid(row, column) => Some((row, column)),
            Self::Free(_) => None,
        }
    }

    pub(crate) const fn free_panel(self) -> Option<usize> {
        match self {
            Self::Grid(_, _) => None,
            Self::Free(id) => Some(id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnerInfo {
    pub(crate) kind: Option<PlotKind>,
    pub(crate) layer_slot: crate::elements::LayerSlot,
    pub(crate) canvas: Option<(usize, usize)>,
    pub(crate) free_panel: Option<usize>,
    // The selection program consumes renderer levels; public occurrence
    // identities and callbacks expose the actual bound keys.
    pub(crate) facet: Option<FacetCell>,
    pub(crate) original_facet: Option<FacetCell>,
    pub(crate) shared: bool,
    // Operation-local mounted occurrence key (Canvas level for Canvas
    // owners, plot registration slot for inset children); stable across rounds
    // and independent of display names or ancestor path strings.
    pub(crate) canvas_occurrence: Option<usize>,
    // Actual component rail index and owning Plot occurrence for rail guides.
    pub(crate) component_rail: Option<u32>,
    pub(crate) plot_occurrence: Option<usize>,
    pub(crate) scope: Option<String>,
    pub(crate) alpha_guide: Option<crate::decorations::legend::alpha::AlphaSectionIdentity>,
    pub(crate) matrix_variable: Option<crate::data::RawKey>,
}

/// Semantic producer description, never a kernel/backend handle.
#[derive(Debug, Clone)]
pub struct NumericOwner<'a>(pub(crate) &'a OwnerInfo);
impl<'a> NumericOwner<'a> {
    /// The local family, absent for independent axes, guides and heterogeneous shared owners.
    pub const fn plot_kind(&self) -> Option<PlotKind> {
        self.0.kind
    }
    /// Explicit Canvas anchor coordinate.
    pub const fn canvas_cell(&self) -> Option<(usize, usize)> {
        self.0.canvas
    }
    /// Raw facet levels.
    pub fn facet_cell(&self) -> Option<&'a FacetCell> {
        self.0.original_facet.as_ref()
    }
    /// Whether this one result is shared by contributing owners.
    pub const fn is_shared(&self) -> bool {
        self.0.shared
    }
    /// Layer slot owning this numeric presentation (`Primary` or `Added(slot)`).
    #[must_use]
    pub const fn layer_slot(&self) -> crate::elements::LayerSlot {
        self.0.layer_slot
    }
    /// The original Matrix variable owning these generated ticks.
    pub fn matrix_variable(&self) -> Option<&'a crate::data::RawKey> {
        self.0.matrix_variable.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Identity {
    Tick(AxisRef, usize),
    GuideTick(usize),
    Heatmap(crate::data::RawKey, crate::data::RawKey),
    Table(usize, Option<usize>, crate::data::RawKey),
    Estimate(String),
    BarEntity(String, Option<String>),
    Base,
    Terminal,
    StageFunnel {
        stage: crate::data::RawKey,
        series: Option<crate::data::RawKey>,
    },
    IndicatorNumber,
    IndicatorDelta,
    Probe(usize),
}
impl Identity {
    fn view(&self) -> NumericIdentity<'_> {
        match self {
            Self::Tick(axis, index) => NumericIdentity::Tick {
                axis: axis.clone(),
                source_index: *index,
            },
            Self::GuideTick(index) => NumericIdentity::GuideTick {
                source_index: *index,
            },
            Self::Heatmap(row, column) => NumericIdentity::HeatmapCell { row, column },
            Self::Table(row_slot, row_id, column_key) => NumericIdentity::TableCell {
                row_slot: *row_slot,
                row_id: *row_id,
                column_key,
            },
            Self::Estimate(category) => NumericIdentity::EstimateRow { category },
            Self::BarEntity(category, series) => NumericIdentity::BarEntity {
                category,
                series: series.as_deref(),
            },
            Self::Base => NumericIdentity::WaterfallBase,
            Self::Terminal => NumericIdentity::WaterfallTerminal,
            Self::StageFunnel { stage, series } => NumericIdentity::StageFunnelStage {
                stage,
                series: series.as_ref(),
            },
            Self::IndicatorNumber => NumericIdentity::IndicatorNumber,
            Self::IndicatorDelta => NumericIdentity::IndicatorDelta,
            Self::Probe(index) => NumericIdentity::Probe { index: *index },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextValue {
    pub(crate) operand: super::operand::Operand,
    pub(crate) identity: Identity,
}
impl ContextValue {
    fn operand(&self) -> NumericOperand<'_> {
        self.operand.view()
    }
}

/// One exact source occurrence in a complete set.
#[derive(Debug, Clone)]
pub struct NumericValue<'a>(pub(crate) &'a ContextValue);
impl<'a> NumericValue<'a> {
    /// Original ordinary or mathematical operand.
    pub fn operand(&self) -> NumericOperand<'a> {
        self.0.operand()
    }
    /// Original semantic identity.
    pub fn identity(&self) -> NumericIdentity<'a> {
        self.0.identity.view()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainInfo {
    pub(crate) limits: (u64, u64),
    pub(crate) data: Option<(u64, u64)>,
    pub(crate) scale: AxisScale,
    pub(crate) origin: NumericRangeOrigin,
}

/// Final scientific domain, without CSS geometry or invented logarithmic inverses.
#[derive(Debug, Clone)]
pub struct NumericDomain<'a>(pub(crate) &'a DomainInfo);
impl<'a> NumericDomain<'a> {
    /// Lower mathematical endpoint.
    pub fn lower(&self) -> NumericOperand<'a> {
        endpoint(self.0.limits.0, &self.0.scale)
    }
    /// Upper mathematical endpoint.
    pub fn upper(&self) -> NumericOperand<'a> {
        endpoint(self.0.limits.1, &self.0.scale)
    }
    /// Raw bounds only when genuinely retained as finite endpoints.
    pub fn data_limits(&self) -> Option<(f64, f64)> {
        self.0
            .data
            .map(|(a, b)| (f64::from_bits(a), f64::from_bits(b)))
    }
    /// Resolved scientific scale coordinates.
    pub fn scale_limits(&self) -> (f64, f64) {
        (
            f64::from_bits(self.0.limits.0),
            f64::from_bits(self.0.limits.1),
        )
    }
    /// Scientific projection scale.
    pub fn scale(&self) -> AxisScale {
        self.0.scale.clone()
    }
    /// Original domain provenance.
    pub const fn origin(&self) -> NumericRangeOrigin {
        self.0.origin
    }
}
fn endpoint<'a>(bits: u64, scale: &AxisScale) -> NumericOperand<'a> {
    if scale.is_log10() {
        NumericOperand::PowerOfTen {
            exponent: f64::from_bits(bits),
        }
    } else {
        NumericOperand::Binary64(f64::from_bits(bits))
    }
}

/// Resolved exact factors and literal selected affixes for one member/common set.
#[derive(Debug, Clone)]
pub struct NumericFactors<'a> {
    pub(crate) multiplier: f64,
    pub(crate) decimal_scale: i16,
    pub(crate) rate: NumericRate,
    pub(crate) scale: &'a SelectedScale,
    pub(crate) unit: Option<&'a NumericUnit>,
}
impl<'a> NumericFactors<'a> {
    /// Exact represented public multiplier.
    pub const fn multiplier(&self) -> f64 {
        self.multiplier
    }
    /// Exact decimal shift.
    pub const fn decimal_scale(&self) -> i16 {
        self.decimal_scale
    }
    /// Explicit rate factor.
    pub const fn rate(&self) -> NumericRate {
        self.rate
    }
    /// A resolved divisor, never AutomaticDecimal.
    pub const fn divisor(&self) -> &'a NumericFactor {
        &self.scale.divisor
    }
    /// Selected literal prefix, not the outer literal affix.
    pub fn prefix(&self) -> &'a str {
        &self.scale.prefix
    }
    /// Selected literal suffix, not the outer literal affix.
    pub fn suffix(&self) -> &'a str {
        &self.scale.suffix
    }
    /// Explicit unit policy.
    pub const fn unit(&self) -> Option<&'a NumericUnit> {
        self.unit
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextInfo {
    pub(crate) owner: OwnerInfo,
    pub(crate) role: NumericRole,
    pub(crate) purpose: NumericPurpose,
    pub(crate) values: Vec<ContextValue>,
    pub(crate) domain: Option<DomainInfo>,
    pub(crate) generation: Option<crate::coordinates::TickGeneration>,
    pub(crate) window: Option<[(u64, u64); 2]>,
}

/// Ordered complete semantic input and nonrecursive built-in helper.
#[derive(Debug, Clone)]
pub struct NumericSetContext<'a> {
    pub(crate) info: &'a ContextInfo,
    pub(crate) values: &'a [NumericValue<'a>],
    pub(crate) format: &'a NumericFormat,
    pub(crate) metadata: &'a FormattedSet,
    pub(crate) operands: &'a [super::operand::Operand],
    pub(crate) required: bool,
    pub(crate) helper: &'a std::cell::OnceCell<FormattedSet>,
}
impl<'a> NumericSetContext<'a> {
    /// Semantic producer.
    pub fn owner(&self) -> NumericOwner<'a> {
        NumericOwner(&self.info.owner)
    }
    /// Actual consumer.
    pub const fn role(&self) -> NumericRole {
        self.info.role
    }
    /// Preference versus actual source.
    pub const fn purpose(&self) -> NumericPurpose {
        self.info.purpose
    }
    /// Every original occurrence, including duplicates, in source order.
    pub const fn values(&self) -> &'a [NumericValue<'a>] {
        self.values
    }
    /// Resolved domain when this owner has one.
    pub fn domain(&self) -> Option<NumericDomain<'a>> {
        self.info.domain.as_ref().map(NumericDomain)
    }
    /// Explicit selected locale.
    pub fn locale(&self) -> &'a NumericLocale {
        self.format.locale_ref()
    }
    /// Common resolved factor/affix only when every member agrees.
    pub fn common_factors(&self) -> Option<NumericFactors<'a>> {
        let first = self.metadata.scales.first()?;
        self.metadata
            .scales
            .iter()
            .all(|scale| scale == first)
            .then(|| self.factors(0))
    }
    /// Built-in conversion of this same complete set, bypassing only the function.
    pub fn format_builtin(&self) -> Result<NumericLabels> {
        let builtin = self.builtin()?;
        Ok(NumericLabels {
            labels: crate::data::source::collect_source(
                builtin
                    .labels
                    .iter()
                    .map(|label| crate::data::source::copy_source_string(label)),
            )?,
            explanation: builtin
                .explanation
                .as_ref()
                .map(Text::try_copy)
                .transpose()?,
        })
    }
    fn builtin(&self) -> Result<&FormattedSet> {
        if self.helper.get().is_none() {
            let result = self.format.function_helper(
                self.operands,
                &self.metadata.scales,
                self.required,
                self.info.purpose == NumericPurpose::IntrinsicProbe,
            )?;
            self.helper.set(result).map_err(|_| {
                crate::Error::Render("numeric helper was initialized recursively".into())
            })?;
        }
        self.helper
            .get()
            .ok_or_else(|| crate::Error::Render("numeric helper result is missing".into()))
    }
    fn factors(&self, index: usize) -> NumericFactors<'a> {
        let (multiplier, decimal_scale, rate) = self.format.factor_inputs();
        NumericFactors {
            multiplier,
            decimal_scale,
            rate,
            scale: &self.metadata.scales[index],
            unit: self.metadata.unit.as_ref(),
        }
    }
}

/// One original occurrence, retaining its complete set and helper precision.
#[derive(Debug, Clone)]
pub struct NumericValueContext<'a> {
    pub(crate) set: &'a NumericSetContext<'a>,
    pub(crate) index: usize,
}
impl<'a> NumericValueContext<'a> {
    /// The complete enclosing semantic set.
    pub const fn set(&self) -> &NumericSetContext<'a> {
        self.set
    }
    /// Original occurrence index.
    pub const fn index(&self) -> usize {
        self.index
    }
    /// Original operand and identity.
    pub fn value(&self) -> &NumericValue<'a> {
        &self.set.values[self.index]
    }
    /// Resolved member factor, even with PerValue selection.
    pub fn factors(&self) -> NumericFactors<'a> {
        self.set.factors(self.index)
    }
    /// Built-in text under the enclosing complete set's precision/factors.
    pub fn format_builtin(&self) -> Result<String> {
        crate::data::source::copy_source_string(&self.set.builtin()?.labels[self.index])
    }
}

/// Owned final callback strings and an optional replacement common explanation.
#[derive(Debug, Clone)]
pub struct NumericLabels {
    labels: Vec<String>,
    explanation: Option<Text>,
}
impl NumericLabels {
    /// Retain final strings without postformatting.
    pub const fn new(labels: Vec<String>) -> Self {
        Self {
            labels,
            explanation: None,
        }
    }
    /// Replace the one configured/generated explanation, retaining ordinary Text semantics.
    #[must_use]
    pub fn explanation(mut self, value: impl Into<Text>) -> Self {
        self.explanation = Some(value.into());
        self
    }
    /// Final strings in occurrence order.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }
    /// Optional replacement explanation.
    pub const fn get_explanation(&self) -> Option<&Text> {
        self.explanation.as_ref()
    }
    /// Consume the owned result.
    pub fn into_parts(self) -> (Vec<String>, Option<Text>) {
        (self.labels, self.explanation)
    }
}
