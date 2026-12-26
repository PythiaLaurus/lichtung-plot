//! Bounded root requests, parent feedback and operation-scoped preparation resources.

use std::cmp::Ordering;

use super::RootSize;
use crate::Error;

const QUANTA_PER_CSS_PIXEL: i64 = 1024;

pub(crate) fn nearest_spatial_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven).map(|value| value.0)
}

pub(crate) fn ceil_spatial_quanta(value: f64) -> Result<i64, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::Ceil).map(|value| value.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LayoutScalar(i64);

#[derive(Debug, Clone, Copy)]
pub(crate) enum SpatialRounding {
    Floor,
    Ceil,
    NearestEven,
}

impl LayoutScalar {
    pub(crate) const fn from_quanta(value: i64) -> Self {
        Self(value)
    }

    pub(crate) const fn quanta(self) -> i64 {
        self.0
    }

    fn is_nonnegative(self) -> bool {
        self.0 >= 0
    }

    fn canonical_dimension(self) -> Option<u32> {
        let value = u128::try_from(self.0).ok()?;
        let quantum = QUANTA_PER_CSS_PIXEL as u128;
        let rounded = value.checked_add(quantum - 1)? / quantum;
        u32::try_from(rounded).ok()
    }

    pub(crate) fn from_css_pixels(value: f64, rounding: SpatialRounding) -> Result<Self, Error> {
        let bits = value.to_bits();
        let exponent_bits = ((bits >> 52) & 0x7ff) as u16;
        if exponent_bits == 0x7ff {
            return Err(Error::Render("layout spatial input must be finite".into()));
        }
        let fraction = bits & 0x000f_ffff_ffff_ffff;
        if exponent_bits == 0 && fraction == 0 {
            return Ok(Self(0));
        }
        let negative = bits >> 63 != 0;
        let significand = if exponent_bits == 0 {
            u128::from(fraction)
        } else {
            u128::from((1_u64 << 52) | fraction)
        };
        let shift = if exponent_bits == 0 {
            -1064
        } else {
            i32::from(exponent_bits) - 1065
        };
        let (quotient, remainder_order) = if shift >= 0 {
            let shift = u32::try_from(shift)
                .map_err(|_| Error::Render("layout quantum shift overflowed".into()))?;
            if shift >= u128::BITS || significand > (u128::MAX >> shift) {
                return Err(Error::Render("layout quantum conversion overflowed".into()));
            }
            (significand << shift, None)
        } else {
            let denominator_shift = shift.unsigned_abs();
            if denominator_shift >= 128 {
                (0, Some(Ordering::Less))
            } else {
                let denominator = 1_u128 << denominator_shift;
                let quotient = significand / denominator;
                let remainder = significand % denominator;
                (
                    quotient,
                    (remainder != 0).then(|| remainder.cmp(&(denominator / 2))),
                )
            }
        };
        let increment = match remainder_order {
            None => false,
            Some(order) => match rounding {
                SpatialRounding::Floor => negative,
                SpatialRounding::Ceil => !negative,
                SpatialRounding::NearestEven => {
                    order == Ordering::Greater || (order == Ordering::Equal && quotient % 2 != 0)
                }
            },
        };
        let magnitude = quotient
            .checked_add(u128::from(increment))
            .ok_or_else(|| Error::Render("layout quantum rounding overflowed".into()))?;
        if negative {
            if magnitude == 1_u128 << 63 {
                Ok(Self(i64::MIN))
            } else {
                let magnitude = i64::try_from(magnitude)
                    .map_err(|_| Error::Render("layout quantum conversion overflowed".into()))?;
                Ok(Self(-magnitude))
            }
        } else {
            i64::try_from(magnitude)
                .map(Self)
                .map_err(|_| Error::Render("layout quantum conversion overflowed".into()))
        }
    }
}

#[allow(
    dead_code,
    reason = "the closed role order is part of canonical structural identity"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
/// Role of a component in the actual measured layout.
#[non_exhaustive]
pub enum AddressRole {
    /// Root component.
    Root,
    /// Root title component.
    RootTitle,
    /// Root subtitle component.
    RootSubtitle,
    /// Root body component.
    RootBody,
    /// Root caption component.
    RootCaption,
    /// Plot body component.
    PlotBody,
    /// Inset child plot component, identified by its original declaration slot.
    Inset,
    /// Canvas body component.
    CanvasBody,
    /// Canvas grid component.
    CanvasGrid,
    /// Facet grid component.
    FacetGrid,
    /// Canvas shared legend component.
    CanvasSharedLegend,
    /// Canvas header component.
    CanvasHeader,
    /// Canvas row title component.
    CanvasRowTitle,
    /// Canvas range group component.
    CanvasRangeGroup,
    /// Canvas cell component.
    CanvasCell,
    /// Canvas free panel component.
    CanvasFreePanel,
    /// Facet header component.
    FacetHeader,
    /// Facet row title component.
    FacetRowTitle,
    /// Facet range group component.
    FacetRangeGroup,
    /// Facet cell component.
    FacetCell,
    /// Data panel component.
    DataPanel,
    /// Panel interior component.
    PanelInterior,
    /// Specialized interior component.
    SpecializedInterior,
    /// Mark layer component.
    MarkLayer,
    /// Mark item component.
    MarkItem,
    /// Heatmap cell component.
    HeatmapCell,
    /// Heatmap merged row component.
    HeatmapMergedRow,
    /// Heatmap value label component.
    HeatmapValueLabel,
    /// Heatmap highlight component.
    HeatmapHighlight,
    /// Beeswarm category component.
    BeeswarmCategory,
    /// Beeswarm point component.
    BeeswarmPoint,
    /// Marginal central component.
    MarginalCentral,
    /// Marginal top component.
    MarginalTop,
    /// Marginal right component.
    MarginalRight,
    /// Matrix cell component.
    MatrixCell,
    /// Matrix mark component.
    MatrixMark,
    /// Categorical category component.
    CategoricalCategory,
    /// Categorical series slot component.
    CategoricalSeriesSlot,
    /// Categorical body mark component.
    CategoricalBodyMark,
    /// Categorical interval component.
    CategoricalInterval,
    /// Categorical value label component.
    CategoricalValueLabel,
    /// Waterfall bar component.
    WaterfallBar,
    /// Waterfall connector component.
    WaterfallConnector,
    /// Waterfall base label component.
    WaterfallBaseLabel,
    /// Waterfall terminal label component.
    WaterfallTerminalLabel,
    /// Stage funnel data label component.
    StageFunnelLabel,
    /// Legend section component.
    LegendSection,
    /// Legend title component.
    LegendTitle,
    /// Legend entry component.
    LegendEntry,
    /// Legend key component.
    LegendKey,
    /// Legend label component.
    LegendLabel,
    /// Guide title component.
    GuideTitle,
    /// Guide gradient component.
    GuideGradient,
    /// Guide label component.
    GuideLabel,
    /// Guide missing block component.
    GuideMissingBlock,
    /// Surface component.
    Surface,
    /// Text panel content component.
    TextPanelContent,
    /// Text panel title component.
    TextPanelTitle,
    /// Text panel body component.
    TextPanelBody,
    /// Inside guide component.
    InsideGuide,
    /// Annotation component.
    Annotation,
    /// Annotation target component.
    AnnotationTarget,
    /// Other overlay component.
    OtherOverlay,
    /// Axis top component.
    AxisTop,
    /// Axis right component.
    AxisRight,
    /// Axis bottom component.
    AxisBottom,
    /// Axis left component.
    AxisLeft,
    /// Axis title component.
    AxisTitle,
    /// Outside guide top component.
    OutsideGuideTop,
    /// Outside guide right component.
    OutsideGuideRight,
    /// Outside guide bottom component.
    OutsideGuideBottom,
    /// Outside guide left component.
    OutsideGuideLeft,
    /// Outside guide auto component.
    OutsideGuideAuto,
    /// Preference metric component.
    PreferenceMetric,
    /// Text component.
    Text,
    /// Glyph component.
    Glyph,
    /// Direct child of one responsive component group.
    ComponentChild,
    /// One outside component rail attached to a Plot.
    ComponentRail,
    /// A real native table anchor in row-major order, including headers.
    TableCell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// One real structural address segment.
pub struct AddressSegment {
    /// Actual component role.
    pub role: AddressRole,
    /// Zero-based slot within that role.
    pub slot_index: u32,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// Address of a measured component within its native root.
pub struct ComponentAddress {
    root: AddressSegment,
    descendants: Option<std::sync::Arc<Vec<AddressSegment>>>,
}

impl std::fmt::Debug for ComponentAddress {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ComponentAddress")
            .field("root", &self.root)
            .field("descendants", &self.descendants())
            .finish()
    }
}

impl ComponentAddress {
    /// Ordered structural address of this measured component, beginning at root.
    pub fn segments(&self) -> impl Iterator<Item = AddressSegment> + '_ {
        std::iter::once(self.root).chain(self.descendants().iter().copied())
    }

    fn descendants(&self) -> &[AddressSegment] {
        self.descendants.as_deref().map_or(&[], Vec::as_slice)
    }

    pub(crate) fn leaf_role(&self) -> AddressRole {
        self.descendants()
            .last()
            .map_or(self.root.role, |segment| segment.role)
    }

    pub(crate) fn leaf_slot_index(&self) -> u32 {
        self.descendants().last().unwrap_or(&self.root).slot_index
    }

    pub(crate) fn under_grid(&self, grid: AddressRole) -> Result<Self, Error> {
        let Some((leaf, prefix)) = self.descendants().split_last() else {
            return Err(Error::Render(
                "child owner must be one root-local cell".into(),
            ));
        };
        let mut result = Self::root();
        for segment in prefix {
            result = result.child(segment.role, segment.slot_index)?;
        }
        result.child(grid, 0)?.child(leaf.role, leaf.slot_index)
    }
    fn is_within(&self, owner: &Self) -> bool {
        self.root == owner.root && self.descendants().starts_with(owner.descendants())
    }
    pub(crate) fn root() -> Self {
        Self {
            root: AddressSegment {
                role: AddressRole::Root,
                slot_index: 0,
            },
            descendants: None,
        }
    }

    pub(crate) fn child(&self, role: AddressRole, slot_index: u32) -> Result<Self, Error> {
        let count = self
            .descendants()
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Render("component address length overflowed".into()))?;

        // The immutable path owns its Vec header and each actual segment. A
        // scope, failure, or feedback clone only shares that admitted payload.

        let mut descendants = Vec::new();
        crate::operation::check()?;
        descendants.try_reserve_exact(count).map_err(|error| {
            Error::Render(
                format!("layout could not reserve canonical component address: {error}").into(),
            )
        })?;
        descendants.extend_from_slice(self.descendants());
        descendants.push(AddressSegment { role, slot_index });
        Ok(Self {
            root: self.root,
            descendants: Some(std::sync::Arc::new(descendants)),
        })
    }

    pub(crate) fn canonical_text_cmp(&self, other: &Self) -> Ordering {
        let root = (
            self.root.role.text_traversal_ordinal(),
            self.root.slot_index,
        )
            .cmp(&(
                other.root.role.text_traversal_ordinal(),
                other.root.slot_index,
            ));
        if root != Ordering::Equal {
            return root;
        }
        self.descendants()
            .iter()
            .map(|segment| (segment.role.text_traversal_ordinal(), segment.slot_index))
            .cmp(
                other
                    .descendants()
                    .iter()
                    .map(|segment| (segment.role.text_traversal_ordinal(), segment.slot_index)),
            )
    }
}

impl AddressRole {
    const fn text_traversal_ordinal(self) -> u16 {
        match self {
            // Plot and Canvas preorder visit their frame/body before the caption.
            Self::RootCaption => u16::MAX,
            _ => self as u16,
        }
    }
}

pub(crate) struct PreparedStage<'a> {
    resources: &'a mut crate::font::canonical::OperationContext,
    reservations: &'a mut ReservationDriver,
}

impl PreparedStage<'_> {
    pub(crate) fn reserve_scalar_presence_map(&mut self) -> Result<Vec<u64>, Error> {
        const SCALAR_MAP_WORDS: usize = 0x11_0000 / u64::BITS as usize;
        let mut presence = Vec::new();
        self.reserve_prepared(
            &mut presence,
            SCALAR_MAP_WORDS,
            "Unicode scalar presence map",
        )?;
        presence.resize(SCALAR_MAP_WORDS, 0);
        Ok(presence)
    }

    pub(crate) fn reserve_prepared<T>(
        &mut self,
        values: &mut Vec<T>,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        self.reservations
            .reserve_growth(ReservationStage::Prepared, values, additional, payload)
    }

    pub(crate) fn reserve_prepared_string(
        &mut self,
        value: &mut String,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        self.reservations
            .enter(ReservationStage::Prepared, payload)?;
        crate::operation::check()?;
        if value.try_reserve(additional).is_err() {
            value
                .try_reserve_exact(additional)
                .map_err(|error| reservation_error(ReservationStage::Prepared, payload, error))?;
        }
        Ok(())
    }

    pub(crate) fn operation(&self) -> crate::font::canonical::OperationContext {
        self.resources.clone()
    }
}

pub(crate) struct FinalStage<'a> {
    pub(crate) capture_picking: bool,
    reservations: &'a mut ReservationDriver,
}

impl FinalStage<'_> {
    pub(crate) fn reserve_capture<T>(
        &mut self,
        values: &mut Vec<T>,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        let needed = values
            .len()
            .checked_add(additional)
            .ok_or_else(|| Error::Render(format!("{payload}: capture length overflow").into()))?;
        if needed <= values.capacity() {
            return Ok(());
        }
        let capacity = needed.max(values.capacity().saturating_mul(2));

        self.reserve_final(values, capacity - values.len(), payload)
    }

    pub(crate) fn reserve_final<T>(
        &mut self,
        values: &mut Vec<T>,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        self.reservations
            .reserve_additional(ReservationStage::Final, values, additional, payload)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReservationStage {
    Prepared,
    Measured,
    Final,
}

impl ReservationStage {
    pub(crate) fn number(self) -> u8 {
        match self {
            Self::Prepared => 1,
            Self::Measured => 2,
            Self::Final => 3,
        }
    }
}

struct ReservationDriver {
    phase: ReservationStage,
}

impl ReservationDriver {
    fn new() -> Self {
        Self {
            phase: ReservationStage::Prepared,
        }
    }

    fn reserve_additional<T>(
        &mut self,
        stage: ReservationStage,
        values: &mut Vec<T>,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        self.enter(stage, payload)?;
        crate::operation::check()?;
        values
            .try_reserve_exact(additional)
            .map_err(|error| reservation_error(stage, payload, error))
    }

    fn reserve_growth<T>(
        &mut self,
        stage: ReservationStage,
        values: &mut Vec<T>,
        additional: usize,
        payload: &str,
    ) -> Result<(), Error> {
        self.enter(stage, payload)?;
        crate::operation::check()?;
        if values.try_reserve(additional).is_err() {
            values
                .try_reserve_exact(additional)
                .map_err(|error| reservation_error(stage, payload, error))?;
        }
        Ok(())
    }

    fn enter(&mut self, stage: ReservationStage, payload: &str) -> Result<(), Error> {
        if self.phase != stage {
            return Err(Error::Render(
                format!(
                    "layout reservation stage {} was requested out of order",
                    stage.number()
                )
                .into(),
            ));
        }
        let _ = payload;
        Ok(())
    }
}

fn reservation_error(
    stage: ReservationStage,
    payload: &str,
    error: impl std::fmt::Display,
) -> Error {
    Error::Render(
        format!(
            "layout reservation stage {} could not reserve {payload}: {error}",
            stage.number()
        )
        .into(),
    )
}

/// One private root request; measurement resolves both dimensions before freeze.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootRequest {
    Natural,
    ExactWidth(u64),
    MaxWidth(u32),
    ExactHeight(u64),
    ExactSize(RootSize),
}

impl RootRequest {
    pub(crate) const fn width(width: f64) -> Self {
        Self::ExactWidth(width.to_bits())
    }

    pub(crate) const fn height(height: f64) -> Self {
        Self::ExactHeight(height.to_bits())
    }

    pub(crate) const fn size(width: f64, height: f64) -> Self {
        Self::ExactSize(RootSize::css(width, height))
    }

    pub(crate) fn select_width(self, preference: f64) -> Result<f64, Error> {
        self.validate()?;
        if let Some(width) = self.exact_width() {
            return Ok(width);
        }
        if !preference.is_finite() || preference <= 0.0 {
            return Err(Error::Render(
                "natural root width preference must be finite and positive".into(),
            ));
        }
        Ok(f64::from(root_dimension(match self {
            Self::MaxWidth(maximum) => preference.min(f64::from(maximum)),
            _ => preference,
        })?))
    }

    pub(crate) fn exact_width(self) -> Option<f64> {
        match self {
            Self::ExactWidth(width) => Some(f64::from_bits(width)),
            Self::ExactSize(size) => size.dimensions().ok().map(|size| size.0),
            _ => None,
        }
    }

    pub(crate) const fn exact_height(self) -> Option<f64> {
        match self {
            Self::ExactHeight(height) => Some(f64::from_bits(height)),
            _ => None,
        }
    }

    pub(crate) const fn exact_size(self) -> Option<RootSize> {
        match self {
            Self::ExactSize(size) => Some(size),
            _ => None,
        }
    }

    pub(crate) const fn automatic_height(self) -> bool {
        !matches!(self, Self::ExactSize(_) | Self::ExactHeight(_))
    }

    #[cfg(test)]
    pub(crate) fn assigned_size(self) -> Result<RootSize, Error> {
        let size = self.exact_size().ok_or_else(|| {
            Error::Render("root content measurement must provide both finite dimensions".into())
        })?;
        size.dimensions()?;
        Ok(size)
    }

    #[cfg(test)]
    pub(crate) fn dimensions(self) -> Result<(f64, f64), Error> {
        self.assigned_size()?.dimensions()
    }

    pub(crate) fn validate(self) -> Result<(), Error> {
        if let Some(size) = self.exact_size() {
            size.dimensions()?;
        } else {
            let width = self.exact_width().unwrap_or(1.);
            let height = self.exact_height().unwrap_or(1.);
            RootSize::new(width, height).dimensions()?;
            if matches!(self, Self::MaxWidth(0)) {
                return Err(Error::Render(
                    "layout maximum width must be positive".into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_size(self, size: RootSize) -> Result<(), Error> {
        let (width, height) = size.dimensions()?;
        if matches!(self, Self::MaxWidth(maximum) if width > f64::from(maximum)) {
            return Err(Error::Render(
                "measured root width exceeds its maximum-width sizing request".into(),
            ));
        }
        if let Some(exact) = self.exact_size() {
            if size != exact {
                return Err(Error::Render(
                    "measured root dimensions do not match the exact assignment".into(),
                ));
            }
        } else if self.exact_width().map_or(width.fract() != 0., |exact| {
            width.to_bits() != exact.to_bits()
        }) || self.exact_height().map_or(height.fract() != 0., |exact| {
            height.to_bits() != exact.to_bits()
        }) {
            return Err(Error::Render(
                "measured root dimensions do not match the sizing request".into(),
            ));
        }
        Ok(())
    }
}
pub(crate) struct MeasuredLayout<Plan> {
    pub(crate) size: RootSize,
    pub(crate) plan: Plan,
}

impl<Plan> MeasuredLayout<Plan> {
    pub(crate) fn new(size: RootSize, plan: Plan) -> Self {
        Self { size, plan }
    }
}

struct RootAllocation<Plan> {
    request: RootRequest,
    size: RootSize,
    plan: Plan,
}

/// One result frozen after parent feedback. Final admission remains a separate stage.
pub(crate) struct FrozenRoot<Plan> {
    allocation: Box<[RootAllocation<Plan>; 1]>,
}

impl<Plan> FrozenRoot<Plan> {
    pub(crate) fn size(&self) -> RootSize {
        self.allocation[0]
            .request
            .validate_size(self.allocation[0].size)
            .expect("frozen root satisfies its original sizing request");
        self.allocation[0].size
    }
    pub(crate) fn plan(&self) -> &Plan {
        &self.allocation[0].plan
    }
}

mod cuts;
mod feedback;
mod tracks;
pub(crate) use cuts::{
    allocate_cut_axis, allocate_free_axis, cut_span_positive_slope, free_axis_span, validate_cuts,
    CutAxisKind, CutRequirement, FreeAxisRequirement, OriginParity,
};
pub(crate) use feedback::{ChildFeedback, ChildFeedbackInputs};
pub(crate) use feedback::{
    FeedbackKind, FeedbackRequestId, FeedbackRound, FitKind, FrameRequirements,
};
pub(crate) use feedback::{TrialCheckpoint, TrialOutcome};
pub(crate) use tracks::{
    allocate_grid_axis, allocate_tracks, grid_hard_minima, normalize_local_tracks, GridRequirement,
    LocalTrackCursor, TrackSizing, TrackSpec,
};

pub(crate) fn required_length(value: f64) -> Result<f64, Error> {
    let length = LayoutScalar::from_css_pixels(value, SpatialRounding::Ceil)?;
    if !length.is_nonnegative() {
        return Err(Error::Render(
            "required layout length must be nonnegative".into(),
        ));
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "required guide lengths are subsequently checked against exact u32 root constraints"
    )]
    let value = length.0 as f64 / 1024.0;
    Ok(value)
}

pub(crate) fn root_dimension(value: f64) -> Result<u32, Error> {
    LayoutScalar::from_css_pixels(value, SpatialRounding::Ceil)?
        .canonical_dimension()
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            Error::Render(
                "natural root dimension is not representable as positive CSS pixels".into(),
            )
        })
}

pub(crate) fn prepare_only<T>(
    prepare: impl FnOnce(&mut PreparedStage<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
    let mut resources = crate::font::canonical::OperationContext::new();
    let mut reservations = ReservationDriver::new();
    prepare(&mut PreparedStage {
        resources: &mut resources,
        reservations: &mut reservations,
    })
}

/// Prepare once, coordinate at most eight complete rounds, then freeze once.
#[cfg(test)]
pub(crate) fn plan_root<Plan, FinalPlan, Prepared>(
    request: RootRequest,
    prepare: impl FnOnce(&mut PreparedStage<'_>) -> Result<Prepared, Error>,
    measure: impl FnMut(
        &Prepared,
        RootRequest,
        &mut FeedbackRound,
    ) -> Result<MeasuredLayout<Plan>, Error>,
    finalize: impl FnOnce(&Prepared, RootSize, Plan, &mut FinalStage<'_>) -> Result<FinalPlan, Error>,
) -> Result<FrozenRoot<FinalPlan>, Error> {
    plan_root_with_options(request, false, false, prepare, measure, finalize)
        .map(|(frozen, _, _)| frozen)
}

pub(crate) fn plan_root_with_options<Plan, FinalPlan, Prepared>(
    request: RootRequest,
    capture_results: bool,
    capture_picking: bool,
    prepare: impl FnOnce(&mut PreparedStage<'_>) -> Result<Prepared, Error>,
    measure: impl FnMut(
        &Prepared,
        RootRequest,
        &mut FeedbackRound,
    ) -> Result<MeasuredLayout<Plan>, Error>,
    finalize: impl FnOnce(&Prepared, RootSize, Plan, &mut FinalStage<'_>) -> Result<FinalPlan, Error>,
) -> Result<
    (
        FrozenRoot<FinalPlan>,
        Option<crate::elements::picking::PickCollector>,
        crate::elements::drawn::DrawnCollector,
    ),
    Error,
> {
    plan_root_with_shared_builds(
        request,
        capture_results,
        capture_picking,
        crate::decorations::legend::build::SharedLegendBuilds::default(),
        prepare,
        measure,
        finalize,
    )
}

pub(crate) fn plan_root_with_shared_builds<Plan, FinalPlan, Prepared>(
    request: RootRequest,
    capture_results: bool,
    capture_picking: bool,
    builds: crate::decorations::legend::build::SharedLegendBuilds,
    prepare: impl FnOnce(&mut PreparedStage<'_>) -> Result<Prepared, Error>,
    mut measure: impl FnMut(
        &Prepared,
        RootRequest,
        &mut FeedbackRound,
    ) -> Result<MeasuredLayout<Plan>, Error>,
    finalize: impl FnOnce(&Prepared, RootSize, Plan, &mut FinalStage<'_>) -> Result<FinalPlan, Error>,
) -> Result<
    (
        FrozenRoot<FinalPlan>,
        Option<crate::elements::picking::PickCollector>,
        crate::elements::drawn::DrawnCollector,
    ),
    Error,
> {
    let resources = crate::font::canonical::OperationContext::with_options_and_legend_builds(
        capture_results,
        capture_picking,
        builds,
    );
    let (mut stages, prepared) = RootStages::prepare(request, resources, prepare)?;
    let measured = stages.measure(request, |assigned, round| {
        measure(&prepared, assigned, round)
    })?;
    stages.freeze(prepared, measured, finalize)
}

/// A root keeps its own resources open across layout negotiation. Only the
/// accepted plan can consume them and seal the fonts.
pub(crate) struct RootStages {
    previous: Option<feedback::RoundState>,
    rounds: usize,
    request: RootRequest,
    resources: crate::font::canonical::OperationContext,
    reservations: ReservationDriver,
}

fn layout_round_limit() -> Error {
    use crate::errors::{BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    Error::Render(
        Diagnostic::new(
            DiagnosticKind::BudgetExceeded {
                resource: BudgetResource::LayoutRounds,
                required: 9,
                limit: 8,
            },
            "layout root feedback exhausted eight rounds",
        )
        .with_context(ErrorContext::new().with_operation(OperationPhase::Layout)),
    )
}

impl RootStages {
    pub(crate) fn prepare<T>(
        request: RootRequest,
        mut resources: crate::font::canonical::OperationContext,
        prepare: impl FnOnce(&mut PreparedStage<'_>) -> Result<T, Error>,
    ) -> Result<(Self, T), Error> {
        request.validate()?;
        crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
        let mut reservations = ReservationDriver::new();
        let prepared = prepare(&mut PreparedStage {
            resources: &mut resources,
            reservations: &mut reservations,
        })?;
        Ok((
            Self {
                previous: None,
                rounds: 0,
                request,
                resources,
                reservations,
            },
            prepared,
        ))
    }

    pub(crate) fn finish_preparation<T>(
        &mut self,
        finish: impl FnOnce(&mut PreparedStage<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        crate::operation::checkpoint()?;
        finish(&mut PreparedStage {
            resources: &mut self.resources,
            reservations: &mut self.reservations,
        })
    }

    /// A parent may add constraints to the accepted assignment before
    /// freezing. Carry over the actual consumed inputs and the round budget.
    pub(crate) fn parent_feedback(&self) -> Result<FeedbackRound, Error> {
        FeedbackRound::new(self.previous.as_ref(), self.rounds)
    }

    pub(crate) fn apply_parent_feedback(&mut self, round: FeedbackRound) {
        self.previous = Some(round.finish());
    }

    pub(crate) fn measure<Plan>(
        &mut self,
        mut assigned: RootRequest,
        mut measure: impl FnMut(RootRequest, &mut FeedbackRound) -> Result<MeasuredLayout<Plan>, Error>,
    ) -> Result<MeasuredLayout<Plan>, Error> {
        use crate::{errors::OperationPhase, operation};
        operation::phase(OperationPhase::Layout)?;
        let request = self.request;
        let reservations = &mut self.reservations;
        reservations.phase = ReservationStage::Measured;
        let mut history = Vec::new();
        reservations.reserve_additional(
            ReservationStage::Measured,
            &mut history,
            1,
            "measured root plan",
        )?;
        let measured = loop {
            operation::checkpoint()?;
            if self.rounds == 8 {
                return Err(layout_round_limit());
            }
            let mut round =
                FeedbackRound::new(history.last().or(self.previous.as_ref()), self.rounds)?;
            self.rounds += 1;
            round.observe_root_request(request)?;
            if let Some(size) = assigned.exact_size() {
                let (width, height) = size.dimensions()?;
                round.observe_number(width)?;
                round.observe_number(height)?;
            } else if let Some(width) = assigned.exact_width() {
                round.observe_number(width)?;
            }
            let result = measure(assigned, &mut round)?;
            assigned.validate_size(result.size)?;
            request.validate_size(result.size)?;
            // Automatic width is chosen by initial bottom-up composition exactly once.
            if assigned.automatic_height() {
                assigned = RootRequest::width(result.size.dimensions()?.0);
            } else if assigned.exact_height().is_some() {
                assigned = RootRequest::ExactSize(result.size);
            }
            let state = round.finish();
            if let Some(error) = state.terminal_error() {
                return Err(error);
            }
            // Measure and validate the current assignment before accepting its plan.
            // Observation equality would require an unconditional duplicate pass.
            if state.feedback_unchanged() {
                if let Some(error) = state.unchanged_error() {
                    return Err(error);
                }
                self.previous = Some(state);
                break result;
            }
            if state.repeats_history(&history) {
                use crate::errors::{
                    Diagnostic, DiagnosticKind, ErrorContext, NonConvergenceReason, OperationPhase,
                };
                return Err(Error::Render(
                    Diagnostic::new(
                        DiagnosticKind::NonConvergence {
                            algorithm: "root layout feedback",
                            iterations: history.len() + 1,
                            reason: NonConvergenceReason::Cycle,
                        },
                        "layout root feedback cycle detected",
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Layout)),
                ));
            }
            if self.rounds == 8 {
                return Err(layout_round_limit());
            }
            reservations.reserve_additional(
                ReservationStage::Measured,
                &mut history,
                1,
                "root feedback state",
            )?;
            history.push(state);
        };
        Ok(measured)
    }

    pub(crate) fn freeze<Prepared, Plan, FinalPlan>(
        self,
        prepared: Prepared,
        measured: MeasuredLayout<Plan>,
        finalize: impl FnOnce(
            &Prepared,
            RootSize,
            Plan,
            &mut FinalStage<'_>,
        ) -> Result<FinalPlan, Error>,
    ) -> Result<
        (
            FrozenRoot<FinalPlan>,
            Option<crate::elements::picking::PickCollector>,
            crate::elements::drawn::DrawnCollector,
        ),
        Error,
    > {
        use crate::{errors::OperationPhase, operation};
        let Self {
            request,
            mut resources,
            mut reservations,
            ..
        } = self;
        let capture_picking = resources.pick_collector.is_some();
        let assigned = measured.size;

        operation::phase(OperationPhase::Freeze)?;
        resources
            .seal_fonts()
            .map_err(|error| Error::from(error).with_prefix("accepted root font sealing"))?;
        reservations.phase = ReservationStage::Final;
        let mut allocation = Vec::new();
        let mut final_stage = FinalStage {
            capture_picking,
            reservations: &mut reservations,
        };
        final_stage.reserve_final(&mut allocation, 1, "frozen root plan")?;
        let plan = finalize(&prepared, assigned, measured.plan, &mut final_stage)?;
        operation::checkpoint()?;
        drop(prepared);

        let collector =
            resources
                .pick_collector
                .take()
                .and_then(|arc| match std::sync::Arc::try_unwrap(arc) {
                    Ok(m) => m.into_inner().ok(),
                    Err(shared) => shared.lock().ok().map(|mut g| std::mem::take(&mut *g)),
                });
        let drawn = match std::sync::Arc::try_unwrap(resources.drawn_collector) {
            Ok(m) => m.into_inner().unwrap_or_default(),
            Err(shared) => shared
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default(),
        };
        drop(resources.palette_cache);
        drop(resources.numeric_presentations);
        drop(resources.tick_positions);
        drop(resources.custom_elements);
        allocation.push(RootAllocation {
            request,
            size: assigned,
            plan,
        });
        let allocation = allocation
            .into_boxed_slice()
            .try_into()
            .unwrap_or_else(|_| unreachable!("one frozen root allocation"));
        Ok((FrozenRoot { allocation }, collector, drawn))
    }
}

#[cfg(test)]
#[path = "kernel/tests.rs"]
mod tests;
