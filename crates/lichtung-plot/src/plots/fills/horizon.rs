//! Signed strips share Area's support, temporal clock, projection and clipping.
//! Thresholds are exact integer multiples in binary64 subnormal units; for
//! automatic width we scale all deviations by the band count instead of
//! rounding the trained width before finding intersections.
use super::geometry::{push_quad, SourceFace, SourcePoint};
use super::FillInterpolate;
use crate::builder::PlotDescription;
use crate::data::{
    source::{reserve_source, RowSourceContext},
    GroupKey, PlotData, RawKey,
};
use crate::input::PlotInput;
use crate::layout::{ComponentAddress, FacetAxes, FacetSpec};
use crate::numeric::binary::{signed_ratio, units, SegmentParameter};
use crate::orchestrator::registration::{RowSelection, Scope};
use crate::plots::heatmap::MAX_CELLS;
use crate::units::Unit;
use crate::{CategoryValues, Error, Result};
use num_bigint::{BigInt, BigUint};

/// Placement of negative deviations within a strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HorizonNegative {
    /// Reflect negative magnitudes above zero and distinguish them by color.
    #[default]
    Mirror,
    /// Draw negative deviations below zero.
    Below,
}

#[derive(Clone, Debug)]
pub(crate) struct HorizonSpec {
    pub(crate) bands: usize,
    pub(crate) width: Option<f64>,
    pub(crate) unit: Option<Unit>,
    pub(crate) negative: HorizonNegative,
    pub(crate) saturate: bool,
}
impl Default for HorizonSpec {
    fn default() -> Self {
        Self {
            bands: 4,
            width: None,
            unit: None,
            negative: HorizonNegative::Mirror,
            saturate: false,
        }
    }
}
impl HorizonSpec {
    pub(crate) fn validate(&self) -> Result<()> {
        if !(1..=4096).contains(&self.bands) {
            return Err(Error::Data("horizon: bands must be in 1..=4096".into()));
        }
        if self.width.is_some_and(|v| !v.is_finite() || v <= 0.)
            || (self.width.is_none() && self.unit.is_some())
        {
            return Err(Error::Data(
                "horizon: band_width must be finite and positive".into(),
            ));
        }
        Ok(())
    }
    fn fixed_width(&self, difference_unit: Option<&Unit>) -> Result<Option<f64>> {
        Ok(match (self.width, self.unit.as_ref(), difference_unit) {
            (Some(w), Some(from), Some(to)) => {
                Some(from.difference()?.converter_to(to)?.convert(w)?)
            }
            (Some(_), Some(_), None) => {
                return Err(Error::Data(
                    "horizon: a measured band width requires a response unit".into(),
                ))
            }
            (w, _, _) => w,
        })
    }
    pub(crate) fn contains(&self, key: &RawKey) -> bool {
        let Some(width) = self.width else {
            return false;
        };
        let RawKey::Tuple(parts) = key else {
            return false;
        };
        let [RawKey::String(sign), RawKey::Float(lower), upper] = parts.as_slice() else {
            return false;
        };
        matches!(sign.as_str(), "positive" | "negative")
            && lower.is_finite()
            && (0..self.bands).any(|n| {
                (width * count(n)).to_bits() == lower.to_bits() && *upper == edge_key(width, n + 1)
            })
    }
}

// Preserve the actual declared boundary even if the product is beyond
// binary64. Such a layer can still have a representable lower edge.
fn edge_key(width: f64, n: usize) -> RawKey {
    let edge = width * count(n);
    if edge.is_finite() {
        RawKey::Float(edge)
    } else {
        RawKey::Tuple(vec![RawKey::Float(width), RawKey::from(n)])
    }
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("validated band count"))
}

pub(crate) fn strips(values: CategoryValues) -> FacetSpec {
    FacetSpec::row(values).axes(FacetAxes::Outer)
}

/// One complete observation, in source order. Gaps have no folded contribution.
#[derive(Debug, Clone)]
pub struct HorizonObservation {
    /// Original positional slot.
    pub slot: usize,
    pub(super) parent_slot: usize,
    /// Explicit or inherited source row ID, when present.
    pub row_id: Option<usize>,
    /// Original graphical group.
    pub group: Option<GroupKey>,
    /// Measured response in the common source unit.
    pub value: f64,
    /// Aligned baseline in that same unit.
    pub baseline: f64,
    /// Signed, uncapped difference.
    pub deviation: f64,
    /// Unsigned contributions in ascending band order.
    pub thickness: Vec<f64>,
    /// Whether the measured magnitude exceeds the declared coverage.
    pub saturated: bool,
}
/// Full-source evaluation, independent of pixel geometry and display windows.
#[derive(Debug, Clone)]
pub struct HorizonResult {
    /// Effective width in source differences. Zero for automatic all-zero input.
    pub band_width: f64,
    /// Whether the width was inferred from all groups.
    pub automatic: bool,
    /// Source response unit, if measured.
    pub unit: Option<Unit>,
    /// Difference unit for width, deviation and thickness.
    pub difference_unit: Option<Unit>,
    /// Complete source observations, before sorting within groups.
    pub observations: std::sync::Arc<[HorizonObservation]>,
    /// Original predictor column, including exact calendar and clock values.
    pub original_x: std::sync::Arc<crate::data::AxisValues>,
    domains: crate::stats::results::ResultDomains,
    pub(super) spec: HorizonSpec,
    step: BigInt,
    divisor: usize,
}
#[derive(Debug, Clone, Copy)]
pub(super) struct Band {
    pub(super) index: usize,
    pub(super) negative: bool,
}
impl Band {
    pub(super) fn key(self, result: &HorizonResult) -> RawKey {
        let sign = if self.negative {
            "negative"
        } else {
            "positive"
        };
        let width = result.spec.width.unwrap_or(result.band_width);
        let mut parts = Vec::with_capacity(4);
        if result.automatic {
            parts.push(RawKey::from("automatic"));
        }
        parts.extend([
            RawKey::from(sign),
            edge_key(width, self.index),
            edge_key(width, self.index + 1),
        ]);
        RawKey::Tuple(parts)
    }
    pub(super) fn direction(self, result: &HorizonResult) -> f64 {
        if self.negative && result.spec.negative == HorizonNegative::Below {
            -1.
        } else {
            1.
        }
    }
}

fn full<T>(chart: &PlotDescription, run: impl FnOnce(PlotData<'_, '_>) -> Result<T>) -> Result<T> {
    let operation = crate::font::canonical::OperationContext::new();
    let scope = Scope::new(
        chart,
        &operation,
        0,
        ComponentAddress::root(),
        RowSelection::Full,
        None,
        None,
    )?;
    let source = RowSourceContext::new(chart, &scope, &operation);
    run(PlotData::checked(chart, &scope, &source, &operation)?)
}
fn rounded(value: BigInt, divisor: usize) -> Result<f64> {
    signed_ratio(value, BigUint::from(divisor) << 1074_usize)
}
pub(super) fn train(
    chart: &PlotDescription,
    side: usize,
    unit: Option<&Unit>,
) -> Result<HorizonResult> {
    let spec = chart.payload.horizon.clone();
    spec.validate()?;
    let PlotInput::Horizon { value, x } = chart.input_ref() else {
        return Err(Error::Render("missing Horizon input".into()));
    };
    let difference_unit = unit.map(Unit::difference).transpose()?;
    let fixed = spec.fixed_width(difference_unit.as_ref())?;
    let converter = super::prepare::convert_to_common_source(
        chart,
        side,
        "horizon",
        "value",
        value.get_unit(),
        unit,
    )?;
    let mut peak = BigInt::ZERO;
    let mut observations = Vec::new();
    full(chart, |data| {
        let (base, _) =
            super::prepare::resolve_area_baseline_column(chart, data, side, unit, "horizon")?;
        reserve_source(&mut observations, data.height())?;
        for (i, b) in base.into_iter().enumerate() {
            crate::operation::check()?;
            let slot = data.row_index(i);
            let Some(baseline) = b else { continue };
            let Some(raw) = super::prepare::read_optional_response(
                value,
                slot,
                data.source_row(i),
                "horizon",
                "value",
            )?
            else {
                continue;
            };
            let value = converter.as_ref().map_or(Ok(raw), |c| c.convert(raw))?;
            let deviation = value - baseline;
            if !deviation.is_finite() {
                return Err(Error::Data(
                    format!(
                        "horizon: deviation at source row {} exceeds binary64",
                        data.source_row(i)
                    )
                    .into(),
                ));
            }
            if fixed.is_none() {
                let magnitude = units(value.max(baseline))? - units(value.min(baseline))?;
                if magnitude > peak {
                    peak = magnitude;
                }
            }
            observations.push(HorizonObservation {
                parent_slot: slot,
                slot: chart.observation_slot(slot),
                row_id: chart.source_row_map().and_then(|ids| ids.get(slot)),
                group: crate::elements::ops::primary_row_group_key(chart, slot),
                value,
                baseline,
                deviation,
                thickness: Vec::new(),
                saturated: false,
            });
        }
        Ok(())
    })?;
    if observations.is_empty() {
        return Err(Error::Data("horizon: no complete observations".into()));
    }
    let (step, divisor) = if let Some(w) = fixed {
        (units(w)?, 1)
    } else {
        (peak, spec.bands)
    };
    let band_width = rounded(step.clone(), divisor)?;
    if band_width == 0. && (fixed.is_some() || step != BigInt::ZERO) {
        return Err(Error::Data(
            "horizon: band width underflows the source unit".into(),
        ));
    }
    fold_rows(&mut observations, &step, divisor, band_width, &spec)?;
    Ok(HorizonResult {
        unit: unit.cloned(),
        difference_unit,
        observations: observations.into(),
        original_x: crate::data::source::source_arc(x.clone())?,
        domains: crate::stats::results::ResultDomains::default(),
        spec,
        automatic: fixed.is_none(),
        band_width,
        step,
        divisor,
    })
}

fn fold_rows(
    observations: &mut [HorizonObservation],
    step: &BigInt,
    divisor: usize,
    band_width: f64,
    spec: &HorizonSpec,
) -> Result<()> {
    crate::operation::check()?;
    // Automatic all-zero input has no layers. Otherwise the result is dense,
    // including zero contributions, across all groups before panel selection.
    if step == &BigInt::ZERO {
        return Ok(());
    }
    let rows = observations.len();
    if rows.checked_mul(spec.bands).is_none_or(|n| n > MAX_CELLS) {
        return Err(Error::Data(format!(
            "horizon: {rows} complete observations x {} bands exceeds the thickness limit of {MAX_CELLS} cells",
            spec.bands
        ).into()));
    }
    let limit = step * spec.bands;
    for row in observations {
        crate::operation::check()?;
        let magnitude =
            (units(row.value.max(row.baseline))? - units(row.value.min(row.baseline))?) * divisor;
        row.saturated = magnitude > limit;
        if row.saturated && !spec.saturate {
            return Err(Error::Data(format!("horizon: deviation {} at source row {} exceeds {} bands of width {band_width}; set saturate=true to mark the limit",row.deviation,row.row_id.unwrap_or(row.slot),spec.bands).into()));
        }
        reserve_source(&mut row.thickness, spec.bands)?;
        for j in 0..spec.bands {
            crate::operation::check()?;
            let residual = &magnitude - step * j;
            if &residual < step {
                row.thickness.push(rounded(residual, divisor)?);
                row.thickness.resize(spec.bands, 0.);
                break;
            }
            row.thickness.push(band_width);
        }
    }

    Ok(())
}

crate::orchestrator::science::stat_result_api!(Horizon, HorizonResult, |source, data, layer| {
    let (prepared, _, _, _) = super::prepare(source, data, None, None)?;
    prepared
        .horizon
        .as_ref()
        .ok_or_else(|| Error::Render("missing prepared Horizon result".into()))?
        .bind(source, data, layer)
});

impl HorizonResult {
    /// Complete observations in the original row order.
    pub fn observations(&self) -> &[HorizonObservation] {
        &self.observations
    }
    /// Actual result table for the selected occurrence.
    pub fn domains(&self) -> &[crate::data::DataDomainInfo] {
        self.domains.infos()
    }
    /// Source relation of an observation in this result.
    pub fn members(
        &self,
        address: impl Into<crate::data::MemberAddress>,
    ) -> Result<Option<crate::data::SourceMembers>> {
        self.domains.members(&address.into())
    }
    /// Source relation within a specific result domain.
    pub fn members_in(
        &self,
        domain: &crate::data::DataDomainRef,
        address: impl Into<crate::data::MemberAddress>,
    ) -> Result<Option<crate::data::SourceMembers>> {
        self.domains.members_in(domain, &address.into())
    }
    pub(crate) fn bind(
        &self,
        source: &PlotDescription,
        data: PlotData<'_, '_>,
        owner: &crate::elements::ElementRef,
    ) -> Result<Self> {
        use crate::data::{DataComponentInfo, DataPayload, SourceMembers};
        let originals = super::draw::collect_role_values(source, owner);
        let refs = originals.iter().collect::<Vec<_>>();
        let mut result = self.clone();
        if !data.is_full_plot() {
            let mut rows = Vec::new();
            reserve_source(&mut rows, data.height())?;
            for i in 0..data.height() {
                crate::operation::check()?;
                let slot = data.row_index(i);
                if let Ok(j) = self
                    .observations
                    .binary_search_by_key(&slot, |r| r.parent_slot)
                {
                    rows.push(self.observations[j].clone());
                }
            }
            result.observations = rows.into();
        }
        let mut members = Vec::new();
        reserve_source(&mut members, result.observations.len())?;
        for row in result.observations.iter() {
            crate::operation::check()?;
            members.push(Some(SourceMembers::from_slots(&refs, [row.parent_slot])?));
        }
        let mut components = Vec::new();
        for name in ["value", "baseline", "deviation"] {
            let values = crate::NumericValues::new(
                name,
                result.observations.iter().map(|r| match name {
                    "value" => r.value,
                    "baseline" => r.baseline,
                    _ => r.deviation,
                }),
            );
            let unit = if name == "deviation" {
                &result.difference_unit
            } else {
                &result.unit
            };
            let values = if let Some(unit) = unit {
                values.unit(unit.clone())?
            } else {
                values
            };
            components.push(DataComponentInfo::scientific_with_members(
                name,
                &DataPayload::Numeric(values),
                &members,
            )?);
        }
        let group = data
            .numeric_facet()
            .and_then(|_| result.observations.first()?.group.as_ref());
        result.domains.push(owner, group, components, members)?;
        Ok(result)
    }
    pub(super) fn faces(
        &self,
        pair: [&SourcePoint; 2],
        mode: FillInterpolate,
        out: &mut Vec<SourceFace>,
    ) -> Result<()> {
        if self.step == BigInt::ZERO {
            return Ok(());
        }
        let [first, second] = pair;
        let first_delta = (units(first.y1)? - units(first.y2)?) * self.divisor;
        let second_delta = (units(second.y1)? - units(second.y2)?) * self.divisor;
        for negative in [false, true] {
            let (start_value, end_value) = if negative {
                (-&first_delta, -&second_delta)
            } else {
                (first_delta.clone(), second_delta.clone())
            };
            for index in 0..self.spec.bands {
                crate::operation::check()?;
                let low = &self.step * index;
                if start_value <= low && end_value <= low {
                    break;
                }
                let high = &low + &self.step;
                let band = Band { index, negative };
                let height = |d: &BigInt| -> Result<f64> {
                    let amount = if d <= &low {
                        0.
                    } else if d >= &high {
                        self.band_width
                    } else {
                        rounded(d - &low, self.divisor)?
                    };
                    Ok(band.direction(self) * amount)
                };
                let left = height(&start_value)?;
                let right = height(&end_value)?;
                let mut emit = |x0, x1, h0, h1| -> Result<()> {
                    let size = out.len();
                    push_quad(out, [x0, x1], [h0, h1], [0., 0.], pair)?;
                    if let Some(face) = out.get_mut(size) {
                        face.band = Some(band);
                    }
                    Ok(())
                };
                let (x0, x1) = (first.x.value(), second.x.value());
                match mode {
                    FillInterpolate::StepPre => emit(x0, x1, right, right)?,
                    FillInterpolate::StepPost => emit(x0, x1, left, left)?,
                    FillInterpolate::StepMid => {
                        let mid = first.x.midpoint(second.x)?;
                        emit(x0, mid, left, left)?;
                        emit(mid, x1, right, right)?;
                    }
                    FillInterpolate::Linear => {
                        // Each layer is affine only between its own lower and upper edges.
                        // Order the two potential crossings by traversal, never by rounded x.
                        let mut start = (x0, left);
                        let edges = if start_value < end_value {
                            [&low, &high]
                        } else {
                            [&high, &low]
                        };
                        for edge in edges {
                            if edge == &start_value
                                || edge == &end_value
                                || (edge < &start_value) == (edge < &end_value)
                            {
                                continue;
                            }
                            let t = SegmentParameter::new(
                                edge - &start_value,
                                &end_value - &start_value,
                            );
                            let x = first.x.interpolate(second.x, &t)?;
                            let y = height(edge)?;
                            emit(start.0, x, start.1, y)?;
                            start = (x, y);
                        }
                        emit(start.0, x1, start.1, right)?;
                    }
                }
            }
        }
        Ok(())
    }
}
