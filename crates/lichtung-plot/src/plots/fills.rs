//! Shared preparation, source-space geometry, clipping, and drawing engine for
//! the sibling filled-region families [`crate::kind::Area`],
//! [`crate::kind::Ribbon`], and [`crate::kind::FillBetween`].

mod horizon;
pub(crate) use horizon::{strips, HorizonSpec};
pub use horizon::{HorizonNegative, HorizonObservation, HorizonResult};
mod draw;
mod geometry;
mod prepare;

use crate::alpha::ResolvedAlpha;
use crate::builder::AxisOrder;
use crate::coordinates::Orientation;
use crate::data::category::CategoryKey;
use crate::data::{CollectivePair, GroupKey};
use crate::elements::ElementRole;
use crate::plots::PlotKind;
use crate::units::Converter;
use crate::BooleanValues;

pub(crate) use draw::{intrinsic_body_minimum, measure_marks, FillPayload};

/// How adjacent valid observations are joined along the predictor axis of an
/// [`Area`](crate::kind::Area), [`Ribbon`](crate::kind::Ribbon), or
/// [`FillBetween`](crate::kind::FillBetween) plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FillInterpolate {
    /// Piecewise linear interpolation between adjacent valid observations.
    #[default]
    Linear,
    /// Vertical transition at the left endpoint, holding the right endpoint across the interval.
    StepPre,
    /// Hold the left endpoint across the interval, transitioning vertically at the right endpoint.
    StepPost,
    /// Vertical transition at the exact original-axis midpoint between adjacent endpoints.
    StepMid,
}

impl FillInterpolate {
    /// Canonical snake_case spelling used in recipes, bindings, and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::StepPre => "step_pre",
            Self::StepPost => "step_post",
            Self::StepMid => "step_mid",
        }
    }

    /// Parse canonical interpolation mode name.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "linear" => Ok(Self::Linear),
            "step_pre" => Ok(Self::StepPre),
            "step_post" => Ok(Self::StepPost),
            "step_mid" => Ok(Self::StepMid),
            _ => Err(crate::Error::Data(
                format!(
                    "unknown fill interpolation {name:?}; expected \"linear\", \"step_pre\", \"step_post\", or \"step_mid\""
                )
                .into(),
            )),
        }
    }
}

/// Selection rule for filling regions between `first` and `second` in
/// [`crate::Plot::fill_between`].
///
/// When no condition is set on the plot, all valid intervals between the two
/// curves are filled.
#[derive(Debug, Clone, PartialEq)]
pub enum FillCondition {
    /// Fill only regions where `first > second`, splitting at exact source-space crossings.
    Above,
    /// Fill only regions where `first < second`, splitting at exact source-space crossings.
    Below,
    /// Fill only adjacent intervals where both endpoints are `true` in the mask.
    Mask(BooleanValues),
}

impl FillCondition {
    /// Canonical mode name for diagnostics and Python readback.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Above => "above",
            Self::Below => "below",
            Self::Mask(_) => "mask",
        }
    }

    /// Borrow the bound boolean mask when this condition is [`Self::Mask`].
    #[must_use]
    pub const fn mask(&self) -> Option<&BooleanValues> {
        match self {
            Self::Mask(mask) => Some(mask),
            Self::Above | Self::Below => None,
        }
    }
}

/// Optional nonlinear unit map retained so edges are clipped and traced in
/// original source coordinates before applying nonlinear unit conversions.
#[derive(Debug, Clone)]
pub(crate) struct AxisCurve {
    pub(crate) map: Converter,
    pub(crate) inverse: Converter,
}

/// One simple (non-self-intersecting) filled quad or triangle span between two
/// adjacent original observations.
///
/// Coordinates are stored in `(predictor, response)` order. When `source_face`
/// is present (nonlinear unit conversion on predictor or response), vertices in
/// `source_face` are in the authored source units before conversion, while
/// `display_face` holds the converted display-unit coordinates.
#[derive(Debug, Clone)]
pub(crate) struct FillSpan {
    band: Option<horizon::Band>,
    /// Display-unit polygon vertices in `(predictor, response)` order (3 or 4 vertices).
    pub(crate) display_face: Vec<[f64; 2]>,
    /// Optional source-unit polygon vertices when either axis uses a nonlinear unit map.
    pub(crate) source_face: Option<Vec<[f64; 2]>>,
    /// Parent table row slots `[start, end]` of the two source endpoints.
    pub(crate) parent_slots: [usize; 2],
}

#[derive(Debug)]
pub(crate) struct FillGroup {
    pub(crate) key: Option<GroupKey>,
    pub(crate) identity: CollectivePair,
    pub(crate) hue_key: Option<CategoryKey>,
    pub(crate) spans: Vec<FillSpan>,
    pub(crate) fill_alpha: Option<ResolvedAlpha>,
}

/// Prepared filled-region geometry shared across `Area`, `Ribbon`, and `FillBetween`.
#[derive(Debug)]
pub(crate) struct PreparedFill {
    caps: Vec<(f64, f64, usize, horizon::Band)>,
    pub(crate) horizon: Option<std::sync::Arc<HorizonResult>>,
    pub(crate) kind: PlotKind,
    pub(crate) orientation: Orientation,
    pub(crate) order: AxisOrder,
    pub(crate) groups: Vec<FillGroup>,
    pub(crate) ranges: [(f64, f64); 2],
    pub(crate) pred_curve: Option<AxisCurve>,
    pub(crate) resp_curve: Option<AxisCurve>,
}

impl PreparedFill {
    pub(crate) const fn element_role(&self) -> ElementRole {
        match self.kind {
            PlotKind::Ribbon => ElementRole::Band,
            _ => ElementRole::Area,
        }
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.groups
            .iter()
            .fold(0_u128, |acc, g| acc.saturating_add(g.spans.len() as u128))
    }

    /// Logical `[predictor, response]` -> physical `[x, y]` axis index mapping.
    pub(crate) fn physical_sides(&self) -> [usize; 2] {
        let logical = match self.orientation {
            Orientation::Vertical => [0, 1],
            Orientation::Horizontal => [1, 0],
        };
        self.order.pair(logical)
    }

    /// Convert a `(predictor, response)` coordinate pair into physical `[x, y]`.
    pub(crate) fn to_physical(&self, pred: f64, resp: f64) -> [f64; 2] {
        let logical = match self.orientation {
            Orientation::Vertical => [pred, resp],
            Orientation::Horizontal => [resp, pred],
        };
        self.order.pair(logical)
    }
}

pub(crate) type PreparedFillResult = (
    PreparedFill,
    [(f64, f64); 2],
    [Option<crate::orchestrator::registration::PreparedCategorySource>; 2],
    Vec<CategoryKey>,
);

pub(crate) fn prepare_for_strips(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    facet_conditions: Option<&[String]>,
    collectives: Option<&[CollectivePair]>,
    trained: &mut Option<std::sync::Arc<HorizonResult>>,
) -> crate::Result<PreparedFillResult> {
    prepare::prepare_fills(chart, data, facet_conditions, collectives, trained)
}
pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    facet_conditions: Option<&[String]>,
    collectives: Option<&[CollectivePair]>,
) -> crate::Result<PreparedFillResult> {
    prepare_for_strips(chart, data, facet_conditions, collectives, &mut None)
}
