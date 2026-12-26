//! Native single-metric `Indicator` plot family (primary value and signed/relative delta).
//!
//! Renders real `ElementRole::IndicatorNumber` and `ElementRole::IndicatorDelta`
//! text marks using the shared `NumericFormat` engine, canonical font admission,
//! `Theme` typography/accent colors, `PickFrame` hit-testing, `DrawnRegistry`
//! extraction, and same-operation `IndicatorResult` readback.

#![deny(missing_docs)]

use std::sync::Arc;

use num_bigint::{BigInt, Sign};
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::builder::PlotDescription;
use crate::data::{DataRole, ExactInteger, IntegerValues, PlotData, SourceMembers, SourceRows};
use crate::elements::model::LocalEditRecord;
use crate::elements::primary_emit::{
    apply_text_theme_override, resolve_primary_role_override, PrimaryMarkTag,
};
use crate::elements::{ElementRef, ElementRole};
use crate::formatting::{
    NegativeZero, NumericNotation, NumericPrecision, NumericPurpose, NumericRadix, NumericRate,
    NumericRole, NumericUnit, NumericUnitPlacement, TrailingZeros,
};
use crate::input::indicator::{Delta, IndicatorInput, IndicatorReduction, IndicatorSource};
use crate::input::PlotInput;
use crate::layout::fit::{self, FitKind, FitOutcome, FitScope, PlanError};
use crate::layout::interior::{MarkPayload, SelectedMarkPlan};
use crate::layout::text::placement;
use crate::layout::text::{PreparedTextRequirement, PreparedTextRole};
use crate::layout::{
    ComponentAddress, Layout, PanelPath, PhysicalTextAlignment, PixelRect, ResolvedTextPlan,
};
use crate::numeric::context::{ContextValue, Identity};
use crate::numeric::format::NumericFormat;
use crate::numeric::operand::Operand;
use crate::numeric::set::NumericPresentation;
use crate::numeric::source::NumericBinding;
use crate::orchestrator::elements_draw::apply_text_layout_record;
use crate::orchestrator::registration::PlotRegistration;
use crate::render::backend::{Backend, PlacedText};
use crate::render::geometry::GeometrySnapshot;
use crate::spec::{PlotMeasureContext, PlotRenderResult, TextWeight};
use crate::stats::{SampleRows, SampleView, Summary};
use crate::text::{TextAlignment, TextAppearance, TextLayout, TextRequestContext};
use crate::theme::{AccentColors, ResolvedTheme, TextTheme};
use crate::units::{Converter, Unit, UnitTarget};
use crate::{Error, NumericValues, Result, Text};

/// Semantic status of the delta channel on an `Indicator` plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndicatorDeltaStatus {
    /// A delta was computed from `value` and `reference`, or directly supplied.
    Available,
    /// A relative delta was requested, but the effective reference is zero;
    /// the primary value is preserved and no synthetic ratio is fabricated.
    Unavailable,
    /// No delta was requested for this indicator.
    None,
}

impl IndicatorDeltaStatus {
    /// Canonical lowercase status spelling (`"available"`, `"unavailable"`, or `"none"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Unavailable => "unavailable",
            Self::None => "none",
        }
    }
}

/// Same-operation scientific result emitted by a prepared `Indicator` plot.
#[derive(Debug, Clone)]
pub struct IndicatorResult(Box<IndicatorData>);

#[derive(Debug, Clone)]
struct IndicatorData {
    value: Option<f64>,
    exact_value: Option<ExactInteger>,
    source_value: Option<f64>,
    source_exact_value: Option<ExactInteger>,
    value_unit: Option<Unit>,
    source_value_unit: Option<Unit>,
    value_label: Option<String>,
    value_reduction: Option<IndicatorReduction>,
    value_members: Option<SourceMembers>,
    reference: Option<f64>,
    exact_reference: Option<ExactInteger>,
    source_reference: Option<f64>,
    source_exact_reference: Option<ExactInteger>,
    reference_unit: Option<Unit>,
    source_reference_unit: Option<Unit>,
    reference_was_omitted: bool,
    reference_reduction: Option<IndicatorReduction>,
    reference_members: Option<SourceMembers>,
    delta: Option<f64>,
    exact_delta: Option<ExactInteger>,
    delta_kind: Option<Delta>,
    delta_status: IndicatorDeltaStatus,
    delta_unit: Option<Unit>,
    delta_label: Option<String>,
    unavailable_reason: Option<String>,
    supplied_delta: bool,
    delta_members: Option<SourceMembers>,
}

impl IndicatorResult {
    /// Resolved displayed primary value as binary64, or `None` in supplied-delta mode.
    #[must_use]
    pub const fn value(&self) -> Option<f64> {
        self.0.value
    }

    /// Exact arbitrary-precision integer value when the displayed value is exact integer.
    #[must_use]
    pub const fn exact_value(&self) -> Option<&ExactInteger> {
        self.0.exact_value.as_ref()
    }

    /// Primary value in its source unit before target-unit conversion.
    #[must_use]
    pub const fn source_value(&self) -> Option<f64> {
        self.0.source_value
    }

    /// Exact arbitrary-precision integer value in its source unit before target-unit conversion.
    #[must_use]
    pub const fn source_exact_value(&self) -> Option<&ExactInteger> {
        self.0.source_exact_value.as_ref()
    }

    /// Displayed physical unit of the primary value, if measured.
    #[must_use]
    pub const fn value_unit(&self) -> Option<&Unit> {
        self.0.value_unit.as_ref()
    }

    /// Original physical unit of the primary value before target-unit conversion.
    #[must_use]
    pub const fn source_value_unit(&self) -> Option<&Unit> {
        self.0.source_value_unit.as_ref()
    }

    /// Rendered text label for `ElementRole::IndicatorNumber`, if present.
    #[must_use]
    pub fn value_label(&self) -> Option<&str> {
        self.0.value_label.as_deref()
    }

    /// Explicit column reduction applied to the primary value, if sourced from a column.
    #[must_use]
    pub const fn value_reduction(&self) -> Option<&IndicatorReduction> {
        self.0.value_reduction.as_ref()
    }

    /// Original contributing source members for the primary value when sourced from a column.
    #[must_use]
    pub const fn value_members(&self) -> Option<&SourceMembers> {
        self.0.value_members.as_ref()
    }

    /// Effective reference value expressed in the display unit, if a delta was computed.
    #[must_use]
    pub const fn reference(&self) -> Option<f64> {
        self.0.reference
    }

    /// Exact arbitrary-precision reference integer when exact in the display unit.
    #[must_use]
    pub const fn exact_reference(&self) -> Option<&ExactInteger> {
        self.0.exact_reference.as_ref()
    }

    /// Explicit reference value in its original source unit.
    #[must_use]
    pub const fn source_reference(&self) -> Option<f64> {
        self.0.source_reference
    }

    /// Exact arbitrary-precision reference integer in its original source unit.
    #[must_use]
    pub const fn source_exact_reference(&self) -> Option<&ExactInteger> {
        self.0.source_exact_reference.as_ref()
    }

    /// Displayed unit of the reference value, if measured.
    #[must_use]
    pub const fn reference_unit(&self) -> Option<&Unit> {
        self.0.reference_unit.as_ref()
    }

    /// Original source unit of the reference value.
    #[must_use]
    pub const fn source_reference_unit(&self) -> Option<&Unit> {
        self.0.source_reference_unit.as_ref()
    }

    /// True when a delta mode was requested without an explicit reference and therefore
    /// used this exact preparation's resolved primary value as its reference.
    #[must_use]
    pub const fn reference_was_omitted(&self) -> bool {
        self.0.reference_was_omitted
    }

    /// Explicit column reduction applied to the reference, if sourced from a column.
    #[must_use]
    pub const fn reference_reduction(&self) -> Option<&IndicatorReduction> {
        self.0.reference_reduction.as_ref()
    }

    /// Original contributing source members for the reference when sourced from a column.
    #[must_use]
    pub const fn reference_members(&self) -> Option<&SourceMembers> {
        self.0.reference_members.as_ref()
    }

    /// Computed or supplied delta value, or `None` when absent or unavailable.
    #[must_use]
    pub const fn delta(&self) -> Option<f64> {
        self.0.delta
    }

    /// Exact arbitrary-precision delta integer when available as an exact integer.
    #[must_use]
    pub const fn exact_delta(&self) -> Option<&ExactInteger> {
        self.0.exact_delta.as_ref()
    }

    /// Requested or supplied delta calculation mode (`Absolute` or `Relative`).
    #[must_use]
    pub const fn delta_kind(&self) -> Option<Delta> {
        self.0.delta_kind
    }

    /// Availability status of the delta channel.
    #[must_use]
    pub const fn delta_status(&self) -> IndicatorDeltaStatus {
        self.0.delta_status
    }

    /// Physical unit of the delta (difference unit for measured absolute delta,
    /// dimensionless `1` or `%` for measured relative delta).
    #[must_use]
    pub const fn delta_unit(&self) -> Option<&Unit> {
        self.0.delta_unit.as_ref()
    }

    /// Rendered text label for `ElementRole::IndicatorDelta`, including any
    /// semantic unavailability message when `delta_status() == Unavailable`.
    #[must_use]
    pub fn delta_label(&self) -> Option<&str> {
        self.0.delta_label.as_deref()
    }

    /// Semantic explanation when `delta_status() == IndicatorDeltaStatus::Unavailable`.
    #[must_use]
    pub fn unavailable_reason(&self) -> Option<&str> {
        self.0.unavailable_reason.as_deref()
    }

    /// True when this indicator was constructed with a precomputed supplied delta
    /// (`Plot::indicator_delta`), without inverting or fabricating a primary value.
    #[must_use]
    pub const fn supplied_delta(&self) -> bool {
        self.0.supplied_delta
    }

    /// Combined contributing source members for the delta when derived from columns.
    #[must_use]
    pub const fn delta_members(&self) -> Option<&SourceMembers> {
        self.0.delta_members.as_ref()
    }
}

/// Configuration owned by `PlotPayload` for `Plot<kind::Indicator>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct IndicatorSpec {
    pub(crate) unit: Option<Unit>,
    pub(crate) reference_unit: Option<Unit>,
    pub(crate) target_unit: Option<UnitTarget>,
    pub(crate) number_format: Option<Arc<NumericFormat>>,
    pub(crate) delta_format: Option<Arc<NumericFormat>>,
}

/// Prepared semantic state for one `Indicator` panel occurrence.
#[derive(Debug)]
pub(crate) struct PreparedIndicator {
    result: IndicatorResult,
    value_slots: Vec<usize>,
    value_single_slot: Option<(usize, Option<usize>)>,
    reference_slots: Vec<usize>,
    delta_direction: i8,
    number_presentation: Option<Arc<NumericPresentation>>,
    delta_presentation: Option<Arc<NumericPresentation>>,
}

/// Frozen drawing payload for one measured `Indicator` panel.
#[derive(Debug)]
pub(crate) struct IndicatorPayload {
    clip: PixelRect,
    number: Option<IndicatorMark>,
    delta: Option<IndicatorMark>,
}

#[derive(Debug)]
enum IndicatorMarkContent {
    Visible(Arc<PlacedText>),
    Hidden { font_size: f64 },
}

#[derive(Debug)]
struct IndicatorMark {
    role: ElementRole,
    content: IndicatorMarkContent,
    single_row: Option<(usize, Option<usize>)>,
    source_members: Option<Arc<SourceMembers>>,
}

impl IndicatorPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        crate::render::backend::with_clip(backend, self.clip, |backend| {
            for mark in self.number.iter().chain(self.delta.iter()) {
                let mut tag = PrimaryMarkTag::role(mark.role);
                if let Some((slot, row_id)) = mark.single_row {
                    tag = tag.with_row(slot, row_id);
                }
                if let Some(members) = &mark.source_members {
                    tag = tag.with_source_members(Arc::clone(members));
                }
                match &mark.content {
                    IndicatorMarkContent::Visible(placed) => tag.draw_label(backend, placed)?,
                    IndicatorMarkContent::Hidden { font_size } => {
                        tag.draw_hidden_label(backend, *font_size)?;
                    }
                }
            }
            Ok(())
        })
    }
}

const DELTA_UNAVAILABLE_LABEL: &str = "Delta unavailable (reference = 0)";
const DELTA_UNAVAILABLE_REASON: &str = "reference is zero";

struct ReducedSource {
    source_f64: f64,
    source_exact: Option<ExactInteger>,
    exact_q: BigRational,
    slots: Vec<usize>,
    single_slot: Option<(usize, Option<usize>)>,
    reduction: Option<IndicatorReduction>,
}

fn exact_integer_from_bigint(value: &BigInt) -> Result<ExactInteger> {
    let (sign, bytes) = value.to_bytes_be();
    ExactInteger::from_parts(sign == Sign::Minus, &bytes)
}

fn resolve_declared_unit(
    intrinsic: Option<&Unit>,
    declared: Option<&Unit>,
    role_name: &str,
) -> Result<Option<Unit>> {
    match (intrinsic, declared) {
        (Some(src), Some(decl)) => {
            if src.accepts_declaration(decl) {
                Ok(Some(decl.clone()))
            } else if decl.accepts_declaration(src) {
                Ok(Some(src.clone()))
            } else {
                Err(Error::Data(
                    format!(
                        "indicator {role_name} unit {:?} conflicts with declared unit {:?}",
                        src.expression(),
                        decl.expression()
                    )
                    .into(),
                ))
            }
        }
        (Some(src), None) => Ok(Some(src.clone())),
        (None, Some(decl)) => Ok(Some(decl.clone())),
        (None, None) => Ok(None),
    }
}

fn is_dimensionless_one(unit: &Unit) -> Result<bool> {
    Ok(unit.same_representation(&Unit::parse("1")?))
}

fn is_percent_unit(unit: &Unit) -> Result<bool> {
    Ok(unit.same_representation(&Unit::parse("%")?))
}

fn validate_ratio_scale(unit: &Unit, context: &str) -> Result<()> {
    if !unit.is_ratio_scale() {
        return Err(Error::Data(
            format!(
                "indicator relative delta is not physically defined on {context} scale {:?}; \
                 use an absolute-zero ratio scale (such as K) or an explicit difference unit",
                unit.expression()
            )
            .into(),
        ));
    }
    Ok(())
}

fn validate_supplied_absolute_unit(unit: &Unit, context: &str) -> Result<()> {
    if unit.may_be_temperature_point() || unit.is_log_position() {
        return Err(Error::Data(
            format!(
                "indicator supplied absolute delta {context} {:?} must be a difference or linear unit, \
                 not a temperature point or logarithmic position",
                unit.expression()
            )
            .into(),
        ));
    }
    Ok(())
}

fn validate_supplied_relative_unit(unit: &Unit, context: &str) -> Result<()> {
    if unit.is_log_position() {
        return Err(Error::Data(
            format!(
                "indicator relative delta {context} {:?} must be dimensionless, not logarithmic",
                unit.expression()
            )
            .into(),
        ));
    }
    let one = Unit::parse("1")?;
    unit.converter_to(&one).map_err(|err| {
        Error::Data(
            format!(
                "indicator relative delta {context} {:?} must be dimensionless: {err}",
                unit.expression()
            )
            .into(),
        )
    })?;
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "validates finiteness, collects valid slots, and evaluates last_valid or summary"
)]
fn reduce_numeric_column(
    values: &NumericValues,
    reduction: &IndicatorReduction,
    selected_slots: Option<&[usize]>,
    source_rows: Option<&SourceRows>,
    effective_unit: Option<&Unit>,
    role_name: &str,
) -> Result<ReducedSource> {
    let slot_count = selected_slots.map_or_else(|| values.len(), <[usize]>::len);
    if slot_count == 0 {
        return Err(Error::Data(
            format!("indicator {role_name} column is empty").into(),
        ));
    }
    if let IndicatorReduction::Summary(summary) = reduction {
        summary.validate()?;
        if matches!(summary, Summary::Sum) && effective_unit.is_some_and(|u| !u.is_additive()) {
            let expr = effective_unit.map_or("", Unit::expression);
            return Err(Error::Data(
                format!(
                    "indicator {role_name} sum reduction requires an additive unit, got {expr:?}"
                )
                .into(),
            ));
        }
    }

    let mut valid_values = Vec::new();
    let mut valid_slots = Vec::new();
    for idx in 0..slot_count {
        if idx.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        let slot = selected_slots.map_or(idx, |s| s[idx]);
        match values.get(slot) {
            Some(Some(v)) => {
                if !v.is_finite() {
                    let row_id = source_rows.and_then(|rows| rows.get(slot));
                    let loc = match row_id {
                        Some(id) => format!("slot {slot} (row_id {id})"),
                        None => format!("slot {slot}"),
                    };
                    return Err(Error::Data(
                        format!("indicator {role_name} column contains non-finite value at {loc}")
                            .into(),
                    ));
                }
                crate::data::source::push_source(&mut valid_values, v)?;
                crate::data::source::push_source(&mut valid_slots, slot)?;
            }
            Some(None) => {}
            None => {
                return Err(Error::Data(
                    format!("indicator {role_name} slot {slot} is out of bounds").into(),
                ));
            }
        }
    }
    if valid_values.is_empty() {
        return Err(Error::Data(
            format!("indicator {role_name} column contains no valid observations").into(),
        ));
    }

    match reduction {
        IndicatorReduction::LastValid => {
            let last_val = *valid_values.last().expect("non-empty valid values");
            let last_slot = *valid_slots.last().expect("non-empty valid slots");
            let row_id = source_rows.and_then(|rows| rows.get(last_slot));
            let exact_q = BigRational::from_float(last_val)
                .ok_or_else(|| Error::Data("indicator value must be finite".into()))?;
            Ok(ReducedSource {
                source_f64: last_val,
                source_exact: None,
                exact_q,
                slots: vec![last_slot],
                single_slot: Some((last_slot, row_id)),
                reduction: Some(reduction.clone()),
            })
        }
        IndicatorReduction::Summary(summary) => {
            let estimate = match (summary, valid_values.as_slice()) {
                // Avoid normalization error and intermediate overflow for a pair.
                (Summary::Mean, [a, b]) => a.midpoint(*b),
                (Summary::Function(_), _) => {
                    let ids = source_rows
                        .map(|rows| {
                            crate::data::source::collect_source(valid_slots.iter().map(|&slot| {
                                rows.get(slot).ok_or_else(|| {
                                    Error::Data(
                                        "indicator: misaligned source_rows for column".into(),
                                    )
                                })
                            }))
                        })
                        .transpose()?;
                    let sample_rows = SampleRows {
                        weights: None,
                        slots: crate::data::source::collect_source(
                            valid_slots.iter().copied().map(Ok),
                        )?,
                        ids,
                        units: None,
                    };
                    let view = SampleView {
                        values: &valid_values,
                        rows: &sample_rows,
                        estimate: None,
                        position: None,
                        category: None,
                        dimensions: &[],
                        series: None,
                        unit: effective_unit,
                    };
                    summary.apply(&view)?
                }
                _ => summary.reduce(&valid_values)?,
            };
            if !estimate.is_finite() {
                return Err(Error::Data(
                    format!("indicator {role_name} reduction is not finite").into(),
                ));
            }
            let exact_q = BigRational::from_float(estimate)
                .ok_or_else(|| Error::Data("indicator estimate must be finite".into()))?;
            Ok(ReducedSource {
                source_f64: estimate,
                source_exact: None,
                exact_q,
                slots: valid_slots,
                single_slot: None,
                reduction: Some(reduction.clone()),
            })
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "exact arbitrary-precision integer reduction across last_valid, sum, mean, quantile and callback"
)]
fn reduce_integer_column(
    values: &IntegerValues,
    reduction: &IndicatorReduction,
    selected_slots: Option<&[usize]>,
    source_rows: Option<&SourceRows>,
    effective_unit: Option<&Unit>,
    role_name: &str,
) -> Result<ReducedSource> {
    let slot_count = selected_slots.map_or_else(|| values.len(), <[usize]>::len);
    if slot_count == 0 {
        return Err(Error::Data(
            format!("indicator {role_name} column is empty").into(),
        ));
    }
    if let IndicatorReduction::Summary(summary) = reduction {
        summary.validate()?;
        if matches!(summary, Summary::Sum) && effective_unit.is_some_and(|u| !u.is_additive()) {
            let expr = effective_unit.map_or("", Unit::expression);
            return Err(Error::Data(
                format!(
                    "indicator {role_name} sum reduction requires an additive unit, got {expr:?}"
                )
                .into(),
            ));
        }
    }

    let mut valid_ints: Vec<ExactInteger> = Vec::new();
    let mut valid_slots: Vec<usize> = Vec::new();
    for idx in 0..slot_count {
        if idx.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        let slot = selected_slots.map_or(idx, |s| s[idx]);
        match values.get(slot) {
            Some(Some(int)) => {
                crate::data::source::push_source(&mut valid_ints, int.clone())?;
                crate::data::source::push_source(&mut valid_slots, slot)?;
            }
            Some(None) => {}
            None => {
                return Err(Error::Data(
                    format!("indicator {role_name} slot {slot} is out of bounds").into(),
                ));
            }
        }
    }
    if valid_ints.is_empty() {
        return Err(Error::Data(
            format!("indicator {role_name} column contains no valid observations").into(),
        ));
    }

    match reduction {
        IndicatorReduction::LastValid => {
            let last_int = valid_ints.pop().expect("non-empty valid integers");
            let last_slot = *valid_slots.last().expect("non-empty valid slots");
            let row_id = source_rows.and_then(|rows| rows.get(last_slot));
            let exact_q = BigRational::from_integer(last_int.to_bigint());
            let source_f64 = Converter::round_rational(&exact_q)?;
            Ok(ReducedSource {
                source_f64,
                source_exact: Some(last_int),
                exact_q,
                slots: vec![last_slot],
                single_slot: Some((last_slot, row_id)),
                reduction: Some(reduction.clone()),
            })
        }
        IndicatorReduction::Summary(Summary::Sum) => {
            let mut sum = BigInt::zero();
            for (i, int) in valid_ints.iter().enumerate() {
                if i.is_multiple_of(1024) {
                    crate::operation::checkpoint()?;
                }
                sum += int.to_bigint();
            }
            let exact_int = exact_integer_from_bigint(&sum)?;
            let exact_q = BigRational::from_integer(sum);
            let source_f64 = Converter::round_rational(&exact_q)?;
            Ok(ReducedSource {
                source_f64,
                source_exact: Some(exact_int),
                exact_q,
                slots: valid_slots,
                single_slot: None,
                reduction: Some(reduction.clone()),
            })
        }
        IndicatorReduction::Summary(Summary::Mean) => {
            let mut sum = BigInt::zero();
            for (i, int) in valid_ints.iter().enumerate() {
                if i.is_multiple_of(1024) {
                    crate::operation::checkpoint()?;
                }
                sum += int.to_bigint();
            }
            let count = BigInt::from(valid_ints.len());
            let exact_q = BigRational::new(sum, count);
            let source_f64 = Converter::round_rational(&exact_q)?;
            Ok(ReducedSource {
                source_f64,
                source_exact: None,
                exact_q,
                slots: valid_slots,
                single_slot: None,
                reduction: Some(reduction.clone()),
            })
        }
        IndicatorReduction::Summary(Summary::Median | Summary::Quantile(_)) => {
            let q = match reduction {
                IndicatorReduction::Summary(Summary::Median) => 0.5,
                IndicatorReduction::Summary(Summary::Quantile(q)) => *q,
                _ => unreachable!(),
            };
            crate::data::source::sort_source_by(&mut valid_ints, Ord::cmp)?;
            let n = valid_ints.len();
            let q_rat = BigRational::from_float(q)
                .ok_or_else(|| Error::Data("summary quantile must be finite".into()))?;
            let h = q_rat * BigRational::from_integer(BigInt::from(n - 1));
            let lo = h.floor().to_integer().to_usize().unwrap_or(0).min(n - 1);
            let hi = h.ceil().to_integer().to_usize().unwrap_or(n - 1).min(n - 1);
            let frac = &h - BigRational::from_integer(BigInt::from(lo));
            let lo_q = BigRational::from_integer(valid_ints[lo].to_bigint());
            let hi_q = BigRational::from_integer(valid_ints[hi].to_bigint());
            let exact_q = &lo_q + frac * (&hi_q - &lo_q);
            let source_f64 = Converter::round_rational(&exact_q)?;
            Ok(ReducedSource {
                source_f64,
                source_exact: None,
                exact_q,
                slots: valid_slots,
                single_slot: None,
                reduction: Some(reduction.clone()),
            })
        }
        IndicatorReduction::Summary(summary @ Summary::Function(_)) => {
            let floats = crate::data::source::collect_source(valid_ints.iter().map(|int| {
                Converter::round_rational(&BigRational::from_integer(int.to_bigint()))
            }))?;
            let ids = source_rows
                .map(|rows| {
                    crate::data::source::collect_source(valid_slots.iter().map(|&slot| {
                        rows.get(slot).ok_or_else(|| {
                            Error::Data("indicator: misaligned source_rows for column".into())
                        })
                    }))
                })
                .transpose()?;
            let sample_rows = SampleRows {
                weights: None,
                slots: crate::data::source::collect_source(valid_slots.iter().copied().map(Ok))?,
                ids,
                units: None,
            };
            let view = SampleView {
                values: &floats,
                rows: &sample_rows,
                estimate: None,
                position: None,
                category: None,
                dimensions: &[],
                series: None,
                unit: effective_unit,
            };
            let estimate = summary.apply(&view)?;
            let exact_q = BigRational::from_float(estimate)
                .ok_or_else(|| Error::Data("indicator estimate must be finite".into()))?;
            Ok(ReducedSource {
                source_f64: estimate,
                source_exact: None,
                exact_q,
                slots: valid_slots,
                single_slot: None,
                reduction: Some(reduction.clone()),
            })
        }
    }
}

fn reduce_source(
    source: &IndicatorSource,
    selected_slots: Option<&[usize]>,
    source_rows: Option<&SourceRows>,
    effective_unit: Option<&Unit>,
    role_name: &str,
) -> Result<ReducedSource> {
    match source {
        IndicatorSource::Scalar(scalar) => {
            scalar.validate()?;
            let exact_q = scalar.value().to_rational()?;
            let source_f64 = scalar.value().to_f64()?;
            let source_exact = scalar.as_integer().cloned();
            Ok(ReducedSource {
                source_f64,
                source_exact,
                exact_q,
                slots: Vec::new(),
                single_slot: None,
                reduction: None,
            })
        }
        IndicatorSource::NumericColumn { values, reduction } => reduce_numeric_column(
            values,
            reduction,
            selected_slots,
            source_rows,
            effective_unit,
            role_name,
        ),
        IndicatorSource::IntegerColumn { values, reduction } => reduce_integer_column(
            values,
            reduction,
            selected_slots,
            source_rows,
            effective_unit,
            role_name,
        ),
    }
}

fn default_value_format(is_integer: bool, unit: Option<&Unit>) -> Result<NumericFormat> {
    let mut format = if is_integer {
        NumericFormat::new(
            NumericNotation::Integer(NumericRadix::Decimal),
            NumericPrecision::Fractional(0),
        )?
    } else {
        NumericFormat::new(NumericNotation::General, NumericPrecision::Significant(16))?
            .trailing_zeros(TrailingZeros::Trim)?
            .negative_zero(NegativeZero::Normalize)?
    };
    if let Some(u) = unit {
        if !is_dimensionless_one(u)? {
            let mut nu = NumericUnit::new(u.canonical_expression(), NumericUnitPlacement::PerLabel);
            if is_percent_unit(u)? {
                nu = nu.separator("");
            }
            format = format.unit(Some(nu))?;
        }
    }
    Ok(format)
}

fn default_relative_delta_format(unit: Option<&Unit>) -> Result<NumericFormat> {
    let base = NumericFormat::new(NumericNotation::General, NumericPrecision::Significant(6))?
        .trailing_zeros(TrailingZeros::Trim)?
        .negative_zero(NegativeZero::Normalize)?;
    if let Some(u) = unit {
        if !is_dimensionless_one(u)? {
            return default_value_format(false, Some(u));
        }
    }
    base.rate(NumericRate::Percent)
}

fn format_indicator_operand(
    operand: Operand,
    role: NumericRole,
    identity: Identity,
    explicit: Option<&Arc<NumericFormat>>,
    default_format: &NumericFormat,
    binding: NumericBinding<'_>,
) -> Result<(String, Arc<NumericPresentation>)> {
    let active = explicit.map_or(default_format, Arc::as_ref);
    let info = binding.context(
        role,
        NumericPurpose::ActualSet,
        vec![ContextValue { operand, identity }],
        None,
    )?;
    let set = active
        .materialize(binding.operation, info, false)?
        .ok_or_else(|| Error::Render("indicator numeric label was not retained".into()))?;
    let label =
        set.labels.first().cloned().ok_or_else(|| {
            Error::Render("indicator numeric presentation produced no label".into())
        })?;
    let presentation = crate::data::source::source_arc(NumericPresentation {
        format: explicit.cloned(),
        set,
    })?;
    Ok((label, presentation))
}

fn selected_slots_for_data(data: &PlotData<'_, '_>) -> Result<Option<Vec<usize>>> {
    if data.is_full_plot() {
        return Ok(None);
    }
    let slots =
        crate::data::source::collect_source((0..data.height()).map(|row| Ok(data.row_index(row))))?;
    Ok(Some(slots))
}

/// Prepare one `Indicator` panel occurrence: resolve units, reduce columns, compute
/// exact deltas, validate physical origin/scale rules, and materialize labels via `NumericFormat`.
#[allow(
    clippy::too_many_lines,
    reason = "single closed semantic preparation for value, reference, unit, delta and formatting"
)]
pub(crate) fn prepare(
    source: &PlotDescription,
    data: PlotData<'_, '_>,
    binding: NumericBinding<'_>,
) -> Result<PreparedIndicator> {
    let PlotInput::Indicator(input) = source.input_ref() else {
        return Err(Error::Render(
            "Indicator preparation requires an Indicator plot".into(),
        ));
    };
    let spec = source.indicator_spec();
    let source_rows = source.source_row_map();
    let facet_slots = selected_slots_for_data(&data)?;

    match input {
        IndicatorInput::DeltaValue {
            delta,
            kind,
            invalid_delta_edit,
        } => {
            if *invalid_delta_edit {
                return Err(Error::Data(
                    "cannot attach a reference or delta mode to a supplied-delta indicator".into(),
                ));
            }
            if spec.reference_unit.is_some() {
                return Err(Error::Data(
                    "supplied-delta indicator does not accept reference_unit".into(),
                ));
            }
            delta.validate()?;
            let src_unit =
                resolve_declared_unit(delta.get_unit(), spec.unit.as_ref(), "delta_value")?;
            let src_q = delta.value().to_rational()?;
            let src_f64 = delta.value().to_f64()?;

            let (mut display_unit, display_f64, display_exact) = match kind {
                Delta::Absolute => {
                    if let Some(u) = &src_unit {
                        validate_supplied_absolute_unit(u, "unit")?;
                        if let Some(target) = &spec.target_unit {
                            if let Some(fixed) = target.fixed_unit() {
                                validate_supplied_absolute_unit(fixed, "target_unit")?;
                            }
                            let resolved = target.resolve(u, (src_f64, src_f64))?;
                            if resolved.same_representation(u) {
                                (Some(resolved), src_f64, delta.as_integer().cloned())
                            } else {
                                let conv = u.converter_to(&resolved)?;
                                let converted = conv.convert_ratio(&src_q)?;
                                (Some(resolved), converted, None)
                            }
                        } else {
                            (Some(u.clone()), src_f64, delta.as_integer().cloned())
                        }
                    } else {
                        if spec.target_unit.is_some() {
                            return Err(Error::Data(
                                "indicator target_unit requires a declared source unit".into(),
                            ));
                        }
                        (None, src_f64, delta.as_integer().cloned())
                    }
                }
                Delta::Relative => {
                    if let Some(u) = &src_unit {
                        validate_supplied_relative_unit(u, "unit")?;
                        if let Some(target) = &spec.target_unit {
                            if let Some(fixed) = target.fixed_unit() {
                                validate_supplied_relative_unit(fixed, "target_unit")?;
                            }
                            let resolved = target.resolve(u, (src_f64, src_f64))?;
                            if resolved.same_representation(u) {
                                (Some(resolved), src_f64, delta.as_integer().cloned())
                            } else {
                                let conv = u.converter_to(&resolved)?;
                                let converted = conv.convert_ratio(&src_q)?;
                                (Some(resolved), converted, None)
                            }
                        } else {
                            (Some(u.clone()), src_f64, delta.as_integer().cloned())
                        }
                    } else {
                        if spec.target_unit.is_some() {
                            return Err(Error::Data(
                                "indicator target_unit requires a declared source unit".into(),
                            ));
                        }
                        (None, src_f64, delta.as_integer().cloned())
                    }
                }
            };

            if *kind == Delta::Relative && display_unit.is_none() {
                display_unit = Some(Unit::parse("1")?);
            }
            let delta_operand = match &display_exact {
                Some(int) => Operand::Integer(int.clone()),
                None => Operand::number(display_f64, false),
            };
            let default_fmt = match kind {
                Delta::Absolute => {
                    default_value_format(display_exact.is_some(), display_unit.as_ref())?
                }
                Delta::Relative => default_relative_delta_format(display_unit.as_ref())?,
            };
            let (delta_label, delta_pres) = format_indicator_operand(
                delta_operand,
                NumericRole::IndicatorDelta,
                Identity::IndicatorDelta,
                spec.delta_format.as_ref(),
                &default_fmt,
                binding,
            )?;
            let delta_direction = if src_q.is_positive() {
                1
            } else if src_q.is_negative() {
                -1
            } else {
                0
            };

            let result = IndicatorResult(Box::new(IndicatorData {
                value: None,
                exact_value: None,
                source_value: None,
                source_exact_value: None,
                value_unit: None,
                source_value_unit: None,
                value_label: None,
                value_reduction: None,
                value_members: None,
                reference: None,
                exact_reference: None,
                source_reference: None,
                source_exact_reference: None,
                reference_unit: None,
                source_reference_unit: None,
                reference_was_omitted: false,
                reference_reduction: None,
                reference_members: None,
                delta: Some(display_f64),
                exact_delta: display_exact,
                delta_kind: Some(*kind),
                delta_status: IndicatorDeltaStatus::Available,
                delta_unit: display_unit,
                delta_label: Some(delta_label),
                unavailable_reason: None,
                supplied_delta: true,
                delta_members: None,
            }));
            Ok(PreparedIndicator {
                result,
                value_slots: Vec::new(),
                value_single_slot: None,
                reference_slots: Vec::new(),
                delta_direction,
                number_presentation: None,
                delta_presentation: Some(delta_pres),
            })
        }
        IndicatorInput::Value {
            value,
            reference,
            delta,
        } => {
            if reference.is_none() && spec.reference_unit.is_some() {
                return Err(Error::Data(
                    "indicator reference_unit requires an explicit reference".into(),
                ));
            }
            let src_value_unit = resolve_declared_unit(value.unit(), spec.unit.as_ref(), "value")?;
            let value_rows = source_rows.filter(|rows| rows.len() == value.len());
            let reduced_value = reduce_source(
                value,
                facet_slots.as_deref(),
                value_rows,
                src_value_unit.as_ref(),
                "value",
            )?;

            // Resolve explicit reference if present, or inherit current preparation's value
            // when a delta mode was explicitly requested without a reference.
            let (reduced_ref, src_ref_unit, reference_was_omitted) = if let Some(ref_src) =
                reference
            {
                let ref_unit = match (ref_src.unit(), spec.reference_unit.as_ref()) {
                    (Some(_), _) | (_, Some(_)) => resolve_declared_unit(
                        ref_src.unit(),
                        spec.reference_unit.as_ref(),
                        "reference",
                    )?,
                    (None, None) => {
                        // A plot-level `.unit(u)` on a bare value also applies to a bare reference,
                        // whereas mixing an intrinsically measured Quantity/column with a bare
                        // reference is rejected to avoid silent unit assumptions.
                        if value.unit().is_none() && spec.unit.is_some() {
                            spec.unit.clone()
                        } else {
                            None
                        }
                    }
                };
                if value.is_column() && ref_src.is_column() && value.len() != ref_src.len() {
                    return Err(Error::Data(
                        "indicator value and reference columns require aligned lengths".into(),
                    ));
                }
                let ref_facet = facet_slots.as_deref();
                let ref_rows = source_rows.filter(|rows| rows.len() == ref_src.len());
                let reduced =
                    reduce_source(ref_src, ref_facet, ref_rows, ref_unit.as_ref(), "reference")?;
                (Some(reduced), ref_unit, false)
            } else if delta.is_some() {
                (None, src_value_unit.clone(), true)
            } else {
                (None, None, false)
            };

            // Enforce unit consistency between value and explicit reference.
            if reduced_ref.is_some() {
                match (&src_value_unit, &src_ref_unit) {
                    (Some(vu), Some(ru)) => {
                        vu.converter_to(ru)?;
                    }
                    (Some(vu), None) => {
                        return Err(Error::Data(
                            format!(
                                "indicator value has unit {:?} while reference is unmeasured; \
                                 declare a compatible unit on reference or omit units on both",
                                vu.expression()
                            )
                            .into(),
                        ));
                    }
                    (None, Some(ru)) => {
                        return Err(Error::Data(
                            format!(
                                "indicator reference has unit {:?} while value is unmeasured; \
                                 declare a compatible unit on value or omit units on both",
                                ru.expression()
                            )
                            .into(),
                        ));
                    }
                    (None, None) => {}
                }
            }

            // Resolve display unit from source value unit + optional target_unit.
            let display_unit = match (&src_value_unit, &spec.target_unit) {
                (Some(vu), Some(target)) => {
                    let mut lo = reduced_value.source_f64;
                    let mut hi = reduced_value.source_f64;
                    if let (Some(ref_r), Some(ru)) = (&reduced_ref, &src_ref_unit) {
                        let r_in_v = if ru.same_representation(vu) {
                            ref_r.source_f64
                        } else {
                            ru.converter_to(vu)?.convert_ratio(&ref_r.exact_q)?
                        };
                        lo = lo.min(r_in_v);
                        hi = hi.max(r_in_v);
                    }
                    Some(target.resolve(vu, (lo, hi))?)
                }
                (Some(vu), None) => Some(vu.clone()),
                (None, Some(_)) => {
                    return Err(Error::Data(
                        "indicator target_unit requires a declared source unit".into(),
                    ));
                }
                (None, None) => None,
            };

            // Convert primary value into display unit (one certified rounding step).
            let (display_value_f64, display_value_exact) = match (&src_value_unit, &display_unit) {
                (Some(vu), Some(du)) if !vu.same_representation(du) => {
                    let conv = vu.converter_to(du)?;
                    (conv.convert_ratio(&reduced_value.exact_q)?, None)
                }
                _ => (reduced_value.source_f64, reduced_value.source_exact.clone()),
            };

            let value_operand = match &display_value_exact {
                Some(int) => Operand::Integer(int.clone()),
                None => Operand::number(display_value_f64, false),
            };
            let default_num_fmt =
                default_value_format(display_value_exact.is_some(), display_unit.as_ref())?;
            let (value_label, number_pres) = format_indicator_operand(
                value_operand,
                NumericRole::IndicatorNumber,
                Identity::IndicatorNumber,
                spec.number_format.as_ref(),
                &default_num_fmt,
                binding,
            )?;

            // Resolve reference & delta if requested.
            let mut display_ref_f64: Option<f64> = None;
            let mut display_ref_exact: Option<ExactInteger> = None;
            let mut source_ref_f64: Option<f64> = None;
            let mut source_ref_exact: Option<ExactInteger> = None;
            let mut ref_reduction: Option<IndicatorReduction> = None;
            let mut ref_slots: Vec<usize> = Vec::new();
            let mut delta_f64: Option<f64> = None;
            let mut delta_exact: Option<ExactInteger> = None;
            let mut delta_status = IndicatorDeltaStatus::None;
            let mut delta_unit: Option<Unit> = None;
            let mut delta_label: Option<String> = None;
            let mut unavailable_reason: Option<String> = None;
            let mut delta_direction: i8 = 0;
            let mut delta_pres: Option<Arc<NumericPresentation>> = None;

            if let Some(kind) = *delta {
                let (ref_q, r_src_f64, r_src_exact) = if let Some(ref_r) = &reduced_ref {
                    ref_reduction.clone_from(&ref_r.reduction);
                    ref_slots.clone_from(&ref_r.slots);
                    (&ref_r.exact_q, ref_r.source_f64, ref_r.source_exact.clone())
                } else {
                    // Omitted reference uses this exact same preparation's value.
                    (
                        &reduced_value.exact_q,
                        reduced_value.source_f64,
                        reduced_value.source_exact.clone(),
                    )
                };
                if !reference_was_omitted {
                    source_ref_f64 = Some(r_src_f64);
                    source_ref_exact.clone_from(&r_src_exact);
                }

                let (disp_ref, disp_ref_int) = match (&src_ref_unit, &display_unit) {
                    (Some(ru), Some(du)) if !ru.same_representation(du) => {
                        let conv = ru.converter_to(du)?;
                        (conv.convert_ratio(ref_q)?, None)
                    }
                    _ => (r_src_f64, r_src_exact),
                };
                display_ref_f64 = Some(disp_ref);
                display_ref_exact = disp_ref_int;

                match kind {
                    Delta::Absolute => {
                        delta_status = IndicatorDeltaStatus::Available;
                        if let Some(du) = &display_unit {
                            delta_unit = Some(du.difference()?);
                        }
                        if reference_was_omitted {
                            delta_f64 = Some(0.0);
                            if display_value_exact.is_some() {
                                delta_exact = Some(ExactInteger::from(0_i64));
                            }
                            delta_direction = 0;
                        } else if let (Some(vu), Some(ru), Some(du)) =
                            (&src_value_unit, &src_ref_unit, &display_unit)
                        {
                            if vu.same_representation(ru) && vu.same_representation(du) {
                                let diff_q = &reduced_value.exact_q - ref_q;
                                let d = Converter::round_rational(&diff_q)?;
                                delta_f64 = Some(d);
                                if display_value_exact.is_some()
                                    && display_ref_exact.is_some()
                                    && diff_q.denom().is_one()
                                {
                                    delta_exact = Some(exact_integer_from_bigint(diff_q.numer())?);
                                }
                                delta_direction = if diff_q.is_positive() {
                                    1
                                } else if diff_q.is_negative() {
                                    -1
                                } else {
                                    0
                                };
                            } else {
                                let v_conv = vu.converter_to(du)?;
                                let r_conv = ru.converter_to(du)?;
                                let d = Converter::difference_in_target(
                                    &v_conv,
                                    &reduced_value.exact_q,
                                    &r_conv,
                                    ref_q,
                                )?;
                                delta_f64 = Some(d);
                                delta_direction = if d > 0.0 {
                                    1
                                } else if d < 0.0 {
                                    -1
                                } else {
                                    0
                                };
                            }
                        } else {
                            let diff_q = &reduced_value.exact_q - ref_q;
                            let d = Converter::round_rational(&diff_q)?;
                            delta_f64 = Some(d);
                            if display_value_exact.is_some()
                                && display_ref_exact.is_some()
                                && diff_q.denom().is_one()
                            {
                                delta_exact = Some(exact_integer_from_bigint(diff_q.numer())?);
                            }
                            delta_direction = if diff_q.is_positive() {
                                1
                            } else if diff_q.is_negative() {
                                -1
                            } else {
                                0
                            };
                        }

                        let operand = match &delta_exact {
                            Some(int) => Operand::Integer(int.clone()),
                            None => Operand::number(delta_f64.expect("available delta"), false),
                        };
                        let default_fmt =
                            default_value_format(delta_exact.is_some(), delta_unit.as_ref())?;
                        let (label, pres) = format_indicator_operand(
                            operand,
                            NumericRole::IndicatorDelta,
                            Identity::IndicatorDelta,
                            spec.delta_format.as_ref(),
                            &default_fmt,
                            binding,
                        )?;
                        delta_label = Some(label);
                        delta_pres = Some(pres);
                    }
                    Delta::Relative => {
                        // Conservative scale check: reject relative delta if any involved unit
                        // has an affine offset, unresolved temperature role, or log scale.
                        if let Some(vu) = &src_value_unit {
                            validate_ratio_scale(vu, "value")?;
                        }
                        if let Some(ru) = &src_ref_unit {
                            validate_ratio_scale(ru, "reference")?;
                        }
                        if let Some(du) = &display_unit {
                            validate_ratio_scale(du, "target")?;
                        }
                        delta_unit = Some(Unit::parse("1")?);
                        if ref_q.is_zero() {
                            // Zero reference: preserve primary value; mark delta unavailable.
                            delta_status = IndicatorDeltaStatus::Unavailable;
                            delta_label = Some(DELTA_UNAVAILABLE_LABEL.to_owned());
                            unavailable_reason = Some(DELTA_UNAVAILABLE_REASON.to_owned());
                            delta_direction = 0;
                        } else {
                            delta_status = IndicatorDeltaStatus::Available;
                            let d = if reference_was_omitted {
                                0.0
                            } else if let (Some(vu), Some(ru)) = (&src_value_unit, &src_ref_unit) {
                                if vu.same_representation(ru) {
                                    let ratio = (&reduced_value.exact_q - ref_q) / ref_q;
                                    Converter::round_rational(&ratio)?
                                } else {
                                    let conv = vu.converter_to(ru)?;
                                    conv.relative_change(&reduced_value.exact_q, ref_q)?
                                }
                            } else {
                                let ratio = (&reduced_value.exact_q - ref_q) / ref_q;
                                Converter::round_rational(&ratio)?
                            };
                            delta_f64 = Some(d);
                            delta_direction = if d > 0.0 {
                                1
                            } else if d < 0.0 {
                                -1
                            } else {
                                0
                            };
                            let default_fmt = default_relative_delta_format(None)?;
                            let (label, pres) = format_indicator_operand(
                                Operand::number(d, false),
                                NumericRole::IndicatorDelta,
                                Identity::IndicatorDelta,
                                spec.delta_format.as_ref(),
                                &default_fmt,
                                binding,
                            )?;
                            delta_label = Some(label);
                            delta_pres = Some(pres);
                        }
                    }
                }
            }

            let result = IndicatorResult(Box::new(IndicatorData {
                value: Some(display_value_f64),
                exact_value: display_value_exact,
                source_value: Some(reduced_value.source_f64),
                source_exact_value: reduced_value.source_exact,
                value_unit: display_unit.clone(),
                source_value_unit: src_value_unit,
                value_label: Some(value_label),
                value_reduction: reduced_value.reduction,
                value_members: None,
                reference: display_ref_f64,
                exact_reference: display_ref_exact,
                source_reference: source_ref_f64,
                source_exact_reference: source_ref_exact,
                reference_unit: if delta.is_some() { display_unit } else { None },
                source_reference_unit: if reduced_ref.is_some() {
                    src_ref_unit
                } else {
                    None
                },
                reference_was_omitted,
                reference_reduction: ref_reduction,
                reference_members: None,
                delta: delta_f64,
                exact_delta: delta_exact,
                delta_kind: *delta,
                delta_status,
                delta_unit,
                delta_label,
                unavailable_reason,
                supplied_delta: false,
                delta_members: None,
            }));

            Ok(PreparedIndicator {
                result,
                value_slots: reduced_value.slots,
                value_single_slot: reduced_value.single_slot,
                reference_slots: ref_slots,
                delta_direction,
                number_presentation: Some(number_pres),
                delta_presentation: delta_pres,
            })
        }
    }
}

fn resolve_indicator_members(
    source: &PlotDescription,
    owner: &ElementRef,
    value_slots: &[usize],
    reference_slots: &[usize],
    has_delta: bool,
) -> Result<(
    Option<SourceMembers>,
    Option<SourceMembers>,
    Option<SourceMembers>,
)> {
    if value_slots.is_empty() && reference_slots.is_empty() {
        return Ok((None, None, None));
    }
    let originals = source.primary_layer_data(&owner.declaration());
    let value_members = if value_slots.is_empty() {
        None
    } else {
        let dv = crate::data::select_value(&originals, DataRole::Value.into())?;
        Some(SourceMembers::from_slots(
            &[&dv],
            value_slots.iter().copied(),
        )?)
    };
    let reference_members = if reference_slots.is_empty() {
        None
    } else {
        let dv = crate::data::select_value(&originals, DataRole::Reference.into())?;
        Some(SourceMembers::from_slots(
            &[&dv],
            reference_slots.iter().copied(),
        )?)
    };
    let delta_members = if has_delta {
        match (&value_members, &reference_members) {
            (Some(vm), Some(rm)) => {
                SourceMembers::concatenate(&[Some(vm.clone()), Some(rm.clone())])?
            }
            _ => value_members.clone().or_else(|| reference_members.clone()),
        }
    } else {
        None
    };
    Ok((value_members, reference_members, delta_members))
}

impl PreparedIndicator {
    /// Materialize the owning same-operation [`IndicatorResult`] bound to `owner`
    /// so column-sourced values and references retain their exact [`SourceMembers`].
    pub(crate) fn scientific_result(
        &self,
        source: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<IndicatorResult> {
        let mut out = self.result.clone();
        let (vm, rm, dm) = resolve_indicator_members(
            source,
            owner,
            &self.value_slots,
            &self.reference_slots,
            self.result.delta_kind().is_some(),
        )?;
        out.0.value_members = vm;
        out.0.reference_members = rm;
        out.0.delta_members = dm;
        Ok(out)
    }

    pub(crate) fn numeric_explanations(&self) -> impl Iterator<Item = &Text> {
        self.number_presentation
            .as_ref()
            .and_then(|p| p.set.explanation.as_ref())
            .into_iter()
            .chain(
                self.delta_presentation
                    .as_ref()
                    .and_then(|p| p.set.explanation.as_ref()),
            )
    }

    pub(crate) fn primary_explanation(&self) -> Option<&Text> {
        self.numeric_explanations().next()
    }
}

struct IndicatorItemSpec {
    text: Text,
    style: TextTheme,
    hidden: bool,
    alignment: TextAlignment,
}

fn base_number_style(theme: &ResolvedTheme) -> Result<TextTheme> {
    let title = &theme.typography.root.title;
    let size = (title.get_font_size() * 1.75).max(28.0);
    title.clone().font_size(size)?.weight(TextWeight::Bold)
}

fn base_delta_style(
    theme: &ResolvedTheme,
    status: IndicatorDeltaStatus,
    direction: i8,
) -> Result<TextTheme> {
    let subtitle = &theme.typography.root.subtitle;
    let color = match status {
        IndicatorDeltaStatus::Available if direction > 0 => {
            let accents = AccentColors::resolve(theme.marks.get_accents(), 2)?;
            crate::theme::color_from_rgb(accents.color(0)?)
        }
        IndicatorDeltaStatus::Available if direction < 0 => {
            let accents = AccentColors::resolve(theme.marks.get_accents(), 2)?;
            crate::theme::color_from_rgb(accents.color(1)?)
        }
        _ => subtitle.get_color(),
    };
    subtitle.clone().color(color)
}

fn resolve_item(
    source: &PlotDescription,
    facet_panel: Option<&PanelPath>,
    role: ElementRole,
    label: &str,
    base_style: &TextTheme,
) -> IndicatorItemSpec {
    let rec: LocalEditRecord = resolve_primary_role_override(source, role, None, facet_panel);
    let style = apply_text_theme_override(base_style, &rec);
    let mut text = Text::new(label);
    text.edit_style(style.clone());
    let mut anchor = None;
    apply_text_layout_record(&mut text, &rec, &mut anchor);
    let alignment = text
        .get_layout()
        .and_then(TextLayout::get_alignment)
        .unwrap_or(TextAlignment::Center);
    let hidden = rec.visible == Some(false) || text.get_layout().is_some_and(TextLayout::hidden);
    IndicatorItemSpec {
        text,
        style,
        hidden,
        alignment,
    }
}

fn resolve_items(
    registered: &PlotRegistration<'_>,
    prepared: &PreparedIndicator,
    theme: &ResolvedTheme,
) -> Result<(Option<IndicatorItemSpec>, Option<IndicatorItemSpec>)> {
    let path = registered.scope.source_facet_path(registered.source);
    let facet = path.as_ref();
    let number = if let Some(label) = prepared.result.value_label() {
        let base = base_number_style(theme)?;
        Some(resolve_item(
            registered.source,
            facet,
            ElementRole::IndicatorNumber,
            label,
            &base,
        ))
    } else {
        None
    };
    let delta = if let Some(label) = prepared.result.delta_label() {
        let base = base_delta_style(
            theme,
            prepared.result.delta_status(),
            prepared.delta_direction,
        )?;
        Some(resolve_item(
            registered.source,
            facet,
            ElementRole::IndicatorDelta,
            label,
            &base,
        ))
    } else {
        None
    };
    Ok((number, delta))
}

/// Register canonical font/glyph census requirements for an `Indicator` plot.
pub(crate) fn append_text_requirements(
    registered: &PlotRegistration<'_>,
    prepared: &PreparedIndicator,
    requirements: &mut Vec<PreparedTextRequirement>,
    body_address: &ComponentAddress,
    body_index: &mut u32,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<()> {
    let theme = &registered.appearance;
    let (number, delta) = resolve_items(registered, prepared, theme)?;
    for item in number.iter().chain(delta.iter()) {
        if item.hidden {
            continue;
        }
        let appearance = TextAppearance::from(&item.style).layout(item.text.get_layout());
        PreparedTextRequirement::push_into(
            requirements,
            body_address.clone(),
            PreparedTextRole::Body,
            *body_index,
            item.text.as_str(),
            &[],
            appearance,
            prepared_stage.as_deref_mut(),
        )
        .map_err(|e| Error::from(e).with_prefix("indicator text census"))?;
        *body_index = body_index
            .checked_add(1)
            .ok_or_else(|| Error::Render("indicator text census index overflowed".into()))?;
    }
    for explanation in prepared.numeric_explanations() {
        let role = &theme.typography.root.subtitle;
        PreparedTextRequirement::push_authored(
            requirements,
            body_address.clone(),
            PreparedTextRole::Body,
            Some(explanation),
            role,
            false,
            prepared_stage.as_deref_mut(),
        )?;
        *body_index = body_index
            .checked_add(1)
            .ok_or_else(|| Error::Render("indicator explanation census index overflowed".into()))?;
    }
    Ok(())
}

fn item_gap(number: Option<&IndicatorItemSpec>, delta: Option<&IndicatorItemSpec>) -> f64 {
    match (number, delta) {
        (Some(n), Some(d)) if !n.hidden && !d.hidden => (d.style.get_font_size() * 0.45).max(6.0),
        _ => 0.0,
    }
}

fn measure_item_intrinsics(
    item: &IndicatorItemSpec,
    theme: &TextRequestContext<'_, '_>,
) -> Result<(f64, f64, f64)> {
    if item.hidden {
        return Ok((0.0, 0.0, 0.0));
    }
    let appearance = TextAppearance::from(&item.style).layout(item.text.get_layout());
    fit::authored_intrinsics(theme, &item.text, appearance, "indicator intrinsic")
}

/// Hard minimum body extent required to render this indicator without overlap.
pub(crate) fn intrinsic_body_minimum(
    registered: Option<&PlotRegistration<'_>>,
    theme: &TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let Some(registered) = registered else {
        return Ok((1.0, 1.0));
    };
    let crate::orchestrator::registration::FamilyRef::Indicator(prepared) =
        registered.family.as_ref()
    else {
        return Ok((1.0, 1.0));
    };
    let (number, delta) = resolve_items(registered, prepared, theme.theme)?;
    let (n_hard, _n_pref, n_h) = match &number {
        Some(item) => measure_item_intrinsics(item, theme)?,
        None => (0.0, 0.0, 0.0),
    };
    let (d_hard, _d_pref, d_h) = match &delta {
        Some(item) => measure_item_intrinsics(item, theme)?,
        None => (0.0, 0.0, 0.0),
    };
    let gap = item_gap(number.as_ref(), delta.as_ref());
    let content_w = n_hard.max(d_hard);
    let content_h = n_h + gap + d_h;
    if content_w <= 0.0 && content_h <= 0.0 {
        return Ok((1.0, 1.0));
    }
    Ok((content_w + 8.0, content_h + 8.0))
}

/// Preferred body extent for automatic standalone or canvas sizing.
pub(crate) fn natural_body_preference(
    registered: Option<&PlotRegistration<'_>>,
    theme: &TextRequestContext<'_, '_>,
    hard: (f64, f64),
) -> Result<(f64, f64)> {
    let Some(registered) = registered else {
        return Ok((hard.0.max(160.0), hard.1.max(88.0)));
    };
    let crate::orchestrator::registration::FamilyRef::Indicator(prepared) =
        registered.family.as_ref()
    else {
        return Ok((hard.0.max(160.0), hard.1.max(88.0)));
    };
    let (number, delta) = resolve_items(registered, prepared, theme.theme)?;
    let (_n_hard, n_pref, n_h) = match &number {
        Some(item) => measure_item_intrinsics(item, theme)?,
        None => (0.0, 0.0, 0.0),
    };
    let (_d_hard, d_pref, d_h) = match &delta {
        Some(item) => measure_item_intrinsics(item, theme)?,
        None => (0.0, 0.0, 0.0),
    };
    let gap = item_gap(number.as_ref(), delta.as_ref());
    let ref_size = number
        .as_ref()
        .or(delta.as_ref())
        .map_or(28.0, |i| i.style.get_font_size());
    let pad_x = (ref_size * 0.75).max(24.0);
    let pad_y = (ref_size * 0.6).max(20.0);
    let pref_w = (n_pref.max(d_pref) + 2.0 * pad_x)
        .max((ref_size * 5.0).max(160.0))
        .max(hard.0);
    let pref_h = (n_h + gap + d_h + 2.0 * pad_y)
        .max((ref_size * 2.4).max(88.0))
        .max(hard.1);
    Ok((pref_w, pref_h))
}

fn measure_item_plan(
    item: &IndicatorItemSpec,
    max_width: f64,
    request: &TextRequestContext<'_, '_>,
    scope: &FitScope,
    owner: &str,
) -> std::result::Result<Option<ResolvedTextPlan>, PlanError> {
    if item.hidden {
        return Ok(None);
    }
    let appearance = TextAppearance::from(&item.style).layout(item.text.get_layout());
    let physical_align = PhysicalTextAlignment::from(item.alignment);
    let plan = match fit::single_authored(
        request,
        &item.text,
        appearance,
        max_width,
        physical_align,
        owner,
        scope,
    )? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(failure) => return Err(PlanError::Fit(failure)),
    };
    Ok(Some(placement::reserve_rotation(plan)?))
}

fn place_item(
    plan: ResolvedTextPlan,
    region: PixelRect,
    alignment: TextAlignment,
) -> Result<PlacedText> {
    let (placement, _bounds) = placement::place_block(&plan, region, alignment, None)?;
    Ok(PlacedText { plan, placement })
}

/// Measure and lay out an `Indicator` panel into its assigned body box.
#[allow(
    clippy::too_many_lines,
    reason = "single closed layout measurement and placement pass for number and delta marks"
)]
pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let crate::orchestrator::registration::FamilyRef::Indicator(prepared) =
        context.registered.family.as_ref()
    else {
        return Err(PlanError::from(Error::Render(
            "Indicator measure called with non-Indicator registration".into(),
        )));
    };
    let raw_panel = context.assignment.local.body;
    let pw = raw_panel.width().max(1.0);
    let ph = raw_panel.height().max(1.0);
    let projection = crate::layout::interior::coordinate::projection_for_panel(
        context.registered,
        raw_panel,
        [(0.0, pw), (0.0, ph)],
        [None, None],
    )?;

    let (number_spec, delta_spec) = resolve_items(context.registered, prepared, request.theme)?;
    let inner_pad_x = (raw_panel.width() * 0.04).clamp(0.0, 8.0);
    let inner_x0 = raw_panel.x0 + inner_pad_x;
    let inner_x1 = (raw_panel.x1 - inner_pad_x).max(inner_x0);
    let available_w = (inner_x1 - inner_x0).max(0.0);

    let scope = context.fit_scope();
    let number_plan = match &number_spec {
        Some(spec) => measure_item_plan(spec, available_w, request, scope, "indicator number")?,
        None => None,
    };
    let delta_plan = match &delta_spec {
        Some(spec) => measure_item_plan(spec, available_w, request, scope, "indicator delta")?,
        None => None,
    };

    let (n_w, n_h) = number_plan
        .as_ref()
        .map_or((0.0, 0.0), ResolvedTextPlan::occupied_size);
    let (d_w, d_h) = delta_plan
        .as_ref()
        .map_or((0.0, 0.0), ResolvedTextPlan::occupied_size);
    let gap = item_gap(number_spec.as_ref(), delta_spec.as_ref());
    let total_h = n_h + gap + d_h;
    let total_w = n_w.max(d_w);

    if total_w > raw_panel.width() + 1e-6 {
        return Err(PlanError::Fit(scope.failure(
            FitKind::Text,
            format!(
                "indicator text width ({total_w:.2}px) exceeds assigned panel width ({:.2}px)",
                raw_panel.width()
            ),
        )));
    }
    if total_h > raw_panel.height() + 1e-6 {
        return Err(PlanError::Fit(scope.failure(
            FitKind::Text,
            format!(
                "indicator text height ({total_h:.2}px) exceeds assigned panel height ({:.2}px)",
                raw_panel.height()
            ),
        )));
    }

    let block_top = raw_panel.y0 + (raw_panel.height() + total_h) * 0.5;
    let mut geometry = GeometrySnapshot::new();

    let (value_members, _ref_members, delta_members) =
        if prepared.value_slots.is_empty() && prepared.reference_slots.is_empty() {
            (None, None, None)
        } else {
            let owner = crate::orchestrator::science::primary(
                context.registered,
                &context.registered.scope.panel_path(),
            )?;
            let (vm, rm, dm) = resolve_indicator_members(
                context.registered.source,
                &owner,
                &prepared.value_slots,
                &prepared.reference_slots,
                prepared.result.delta_kind().is_some(),
            )?;
            (vm.map(Arc::new), rm.map(Arc::new), dm.map(Arc::new))
        };

    let number_mark = match (number_spec, number_plan) {
        (Some(spec), Some(plan)) => {
            let region = PixelRect::new(inner_x0, inner_x1, block_top - n_h, block_top);
            let placed = place_item(plan, region, spec.alignment)?;
            if !placed.plan.lines.is_empty() {
                geometry.text(placed.placement, &placed.plan, Some(raw_panel))?;
            }
            Some(IndicatorMark {
                role: ElementRole::IndicatorNumber,
                content: IndicatorMarkContent::Visible(crate::data::source::source_arc(placed)?),
                single_row: prepared.value_single_slot,
                source_members: value_members,
            })
        }
        (Some(spec), None) => Some(IndicatorMark {
            role: ElementRole::IndicatorNumber,
            content: IndicatorMarkContent::Hidden {
                font_size: spec.style.get_font_size(),
            },
            single_row: prepared.value_single_slot,
            source_members: value_members,
        }),
        (None, _) => None,
    };

    let delta_mark = match (delta_spec, delta_plan) {
        (Some(spec), Some(plan)) => {
            let delta_top = block_top - n_h - gap;
            let region = PixelRect::new(inner_x0, inner_x1, delta_top - d_h, delta_top);
            let placed = place_item(plan, region, spec.alignment)?;
            if !placed.plan.lines.is_empty() {
                geometry.text(placed.placement, &placed.plan, Some(raw_panel))?;
            }
            Some(IndicatorMark {
                role: ElementRole::IndicatorDelta,
                content: IndicatorMarkContent::Visible(crate::data::source::source_arc(placed)?),
                single_row: None,
                source_members: delta_members,
            })
        }
        (Some(spec), None) => Some(IndicatorMark {
            role: ElementRole::IndicatorDelta,
            content: IndicatorMarkContent::Hidden {
                font_size: spec.style.get_font_size(),
            },
            single_row: None,
            source_members: delta_members,
        }),
        (None, _) => None,
    };

    let mut layout = Layout::envelope(projection.panel_box());
    layout.projection = projection;
    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
    )
    .with_self_managed_decorations();
    result.grid_axis_gutters = Some([0.0; 4]);
    result.marks = Some(crate::data::source::source_arc(SelectedMarkPlan {
        payload: MarkPayload::Indicator(IndicatorPayload {
            clip: raw_panel,
            number: number_mark,
            delta: delta_mark,
        }),
        geometry,
    })?);
    Ok(result)
}
